mod objects;

use super::connection::{MySqlDatabase, map_mysql_error, row_i32, row_opt_string, row_string};
use crate::db::error::DbResult;
use crate::db::metadata::{ColumnMetadata, ForeignKeyMetadata};
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};
use mysql::prelude::Queryable;
use mysql::{Conn, Row};
use std::collections::HashMap;

pub(crate) fn quote_mysql_ident(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

pub(crate) fn quote_mysql_qualified(name: &str) -> String {
    name.split('.')
        .map(quote_mysql_ident)
        .collect::<Vec<_>>()
        .join(".")
}

pub(crate) fn split_mysql_table_name(name: &str) -> (Option<&str>, &str) {
    name.split_once('.')
        .map(|(s, n)| (Some(s), n))
        .unwrap_or((None, name))
}

pub(crate) fn format_mysql_qualified(_active_schema: &str, schema: &str, name: &str) -> String {
    if schema.is_empty() {
        name.to_string()
    } else {
        format!("{schema}.{name}")
    }
}

pub(crate) fn resolve_active_schema(conn: &mut Conn, schemas: &[String]) -> DbResult<String> {
    let current: Option<String> = conn
        .query_first("SELECT DATABASE()")
        .map_err(|e| map_mysql_error("SELECT DATABASE()", e))?
        .flatten();
    if let Some(db) = current.filter(|s| !s.is_empty()) {
        return Ok(db);
    }
    Ok(schemas.first().cloned().unwrap_or_default())
}

impl MySqlDatabase {
    pub fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot> {
        let mut conn = self.conn.lock().expect("mysql connection lock");

        let schemas: Vec<String> = conn
            .query(
                "SELECT schema_name
                 FROM information_schema.schemata
                 WHERE schema_name NOT IN ('information_schema', 'mysql', 'performance_schema', 'sys')
                 ORDER BY schema_name",
            )
            .map_err(|e| map_mysql_error("load MySQL schemas", e))?;

        let active_schema = resolve_active_schema(&mut conn, &schemas)?;
        let mut snapshot = SchemaSnapshot {
            schemas,
            ..Default::default()
        };

        if active_schema.is_empty() {
            return Ok(snapshot);
        }

        // 1. Tables and views in active schema.
        let rel_rows: Vec<Row> = conn
            .exec(
                "SELECT table_schema, table_name, table_type
                 FROM information_schema.tables
                 WHERE table_schema = ?
                   AND table_type IN ('BASE TABLE', 'VIEW', 'SYSTEM VERSIONED')
                 ORDER BY table_name",
                (&active_schema,),
            )
            .map_err(|e| map_mysql_error("load MySQL tables", e))?;

        let mut view_defs: HashMap<String, String> = HashMap::new();
        let view_def_rows: Vec<Row> = conn
            .exec(
                "SELECT table_name, view_definition
                 FROM information_schema.views
                 WHERE table_schema = ?",
                (&active_schema,),
            )
            .map_err(|e| map_mysql_error("load MySQL view definitions", e))?;
        for r in &view_def_rows {
            if let Some(def) = row_opt_string(r, 1) {
                view_defs.insert(row_string(r, 0), def);
            }
        }

        for r in &rel_rows {
            let schema = row_string(r, 0);
            let name = row_string(r, 1);
            let kind = row_string(r, 2);
            let qualified = format_mysql_qualified(&active_schema, &schema, &name);
            if kind == "VIEW" {
                let sql = view_defs.get(&name).cloned();
                snapshot.objects.push(SchemaObject {
                    name: qualified,
                    object_type: SchemaObjectType::View,
                    table_name: None,
                    detail: None,
                    sql,
                });
            } else {
                snapshot.objects.push(SchemaObject {
                    name: qualified.clone(),
                    object_type: SchemaObjectType::Table,
                    table_name: None,
                    detail: None,
                    sql: None,
                });
                snapshot.tables.push(TableSchema {
                    name: qualified,
                    columns: Vec::new(),
                    foreign_keys: Vec::new(),
                });
            }
        }

        // 2. Primary-key ordinal positions (actual key order, not table column ordinal).
        let pk_rows: Vec<Row> = conn
            .exec(
                "SELECT table_name, column_name, ordinal_position
                 FROM information_schema.key_column_usage
                 WHERE table_schema = ?
                   AND constraint_name = 'PRIMARY'
                 ORDER BY table_name, ordinal_position",
                (&active_schema,),
            )
            .map_err(|e| map_mysql_error("load MySQL primary keys", e))?;
        let mut pk_positions: HashMap<(String, String), i32> = HashMap::new();
        for r in &pk_rows {
            pk_positions.insert((row_string(r, 0), row_string(r, 1)), row_i32(r, 2));
        }

        // 3. Columns for all tables in the active schema.
        let col_rows: Vec<Row> = conn
            .exec(
                "SELECT table_name, column_name, column_type, is_nullable, column_default
                 FROM information_schema.columns
                 WHERE table_schema = ?
                 ORDER BY table_name, ordinal_position",
                (&active_schema,),
            )
            .map_err(|e| map_mysql_error("load MySQL columns", e))?;
        let mut cols_by_table: HashMap<String, Vec<ColumnMetadata>> = HashMap::new();
        for r in &col_rows {
            let tbl = row_string(r, 0);
            let col_name = row_string(r, 1);
            let pk_pos = pk_positions
                .get(&(tbl.clone(), col_name.clone()))
                .copied()
                .unwrap_or(0);
            cols_by_table.entry(tbl).or_default().push(ColumnMetadata {
                name: col_name,
                data_type: row_string(r, 2),
                not_null: row_string(r, 3) == "NO",
                default_value: row_opt_string(r, 4),
                primary_key_position: pk_pos,
            });
        }

        // 4. Foreign keys for all tables in the active schema.
        let fk_rows: Vec<Row> = conn
            .exec(
                "SELECT k.table_name, k.constraint_name, k.ordinal_position,
                        k.column_name, k.referenced_table_schema, k.referenced_table_name,
                        k.referenced_column_name, r.update_rule, r.delete_rule
                 FROM information_schema.key_column_usage k
                 JOIN information_schema.referential_constraints r
                   ON r.constraint_schema = k.table_schema
                  AND r.constraint_name = k.constraint_name
                  AND r.table_name = k.table_name
                 WHERE k.table_schema = ?
                   AND k.referenced_table_name IS NOT NULL
                 ORDER BY k.table_name, k.constraint_name, k.ordinal_position",
                (&active_schema,),
            )
            .map_err(|e| map_mysql_error("load MySQL foreign keys", e))?;
        let mut fks_by_table: HashMap<String, Vec<ForeignKeyMetadata>> = HashMap::new();
        let mut fk_ids: HashMap<(String, String), i32> = HashMap::new();
        let mut next_fk_id = 0i32;
        for r in &fk_rows {
            let tbl = row_string(r, 0);
            let constraint = row_string(r, 1);
            let id = *fk_ids.entry((tbl.clone(), constraint)).or_insert_with(|| {
                let id = next_fk_id;
                next_fk_id += 1;
                id
            });
            let referenced_table =
                format_mysql_qualified(&active_schema, &row_string(r, 4), &row_string(r, 5));
            fks_by_table
                .entry(tbl)
                .or_default()
                .push(ForeignKeyMetadata {
                    id,
                    sequence: row_i32(r, 2),
                    referenced_table,
                    from_column: row_string(r, 3),
                    to_column: row_opt_string(r, 6),
                    on_update: row_string(r, 7),
                    on_delete: row_string(r, 8),
                });
        }

        for table in &mut snapshot.tables {
            let (_, plain_name) = split_mysql_table_name(&table.name);
            if let Some(cols) = cols_by_table.remove(plain_name) {
                table.columns = cols;
            }
            if let Some(fks) = fks_by_table.remove(plain_name) {
                table.foreign_keys = fks;
            }
        }

        objects::load_indexes(&mut conn, &active_schema, &mut snapshot)?;
        objects::load_triggers(&mut conn, &active_schema, &mut snapshot)?;
        objects::load_routines(&mut conn, &active_schema, &mut snapshot)?;

        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_splits_mysql_identifiers() {
        assert_eq!(quote_mysql_ident("users"), "`users`");
        assert_eq!(quote_mysql_ident("bad`name"), "`bad``name`");
        assert_eq!(quote_mysql_qualified("app.orders"), "`app`.`orders`");
        assert_eq!(
            split_mysql_table_name("app.orders"),
            (Some("app"), "orders")
        );
        assert_eq!(split_mysql_table_name("orders"), (None, "orders"));
        let active_qualified = format_mysql_qualified("app", "app", "orders");
        assert_eq!(active_qualified, "app.orders");
        assert_eq!(
            SchemaSnapshot::split_qualified_name(&active_qualified),
            ("app", "orders")
        );

        let external_qualified = format_mysql_qualified("app", "billing", "invoices");
        assert_eq!(external_qualified, "billing.invoices");
        assert_eq!(
            SchemaSnapshot::split_qualified_name(&external_qualified),
            ("billing", "invoices")
        );

        assert_eq!(format_mysql_qualified("", "", "orders"), "orders");
    }
}
