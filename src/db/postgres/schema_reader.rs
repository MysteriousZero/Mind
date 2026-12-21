#[path = "schema_reader_objects.rs"]
mod objects;
#[path = "schema_reader_types.rs"]
mod types;

use super::connection::{PostgresDatabase, map_pg_error};
use crate::db::error::DbResult;
use crate::db::metadata::ColumnMetadata;
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};
use objects::{load_pg_foreign_keys_and_ddl, load_pg_objects};
use std::collections::HashMap;
use types::load_pg_custom_types;

pub(super) fn pg_fk_action(code: &str) -> &'static str {
    match code.trim() {
        "c" => "CASCADE",
        "r" => "RESTRICT",
        "n" => "SET NULL",
        "d" => "SET DEFAULT",
        _ => "NO ACTION",
    }
}

pub(super) fn split_qualified_name(raw: &str) -> (&str, &str) {
    if let Some((schema, name)) = raw.split_once('.') {
        (schema, name)
    } else {
        ("public", raw)
    }
}

pub(super) fn format_qualified_name(schema: &str, name: &str) -> String {
    if schema == "public" {
        name.to_string()
    } else {
        format!("{schema}.{name}")
    }
}

pub(super) fn quote_pg_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

pub(super) fn quote_pg_qualified(raw_name: &str) -> String {
    let (schema, table) = split_qualified_name(raw_name);
    format!("{}.{}", quote_pg_ident(schema), quote_pg_ident(table))
}

impl PostgresDatabase {
    pub fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot> {
        let mut client = self.client.lock().expect("postgres client lock");

        // 0. Non-system schemas (including empty schemas)
        let schemas_sql = "
            SELECT nspname
            FROM pg_namespace
            WHERE nspname NOT IN ('pg_catalog', 'information_schema')
              AND nspname NOT LIKE 'pg_toast%'
              AND nspname NOT LIKE 'pg_temp%'
            ORDER BY
                CASE WHEN nspname = 'public' THEN 0 ELSE 1 END,
                nspname
        ";
        let schema_rows = client
            .query(schemas_sql, &[])
            .map_err(|err| map_pg_error(schemas_sql, err))?;
        let schemas: Vec<String> = schema_rows.iter().map(|r| r.get(0)).collect();

        // 1. Tables, foreign tables, views, and materialized views
        let rel_sql = "
            SELECT
                n.nspname AS schema_name,
                c.relname AS object_name,
                CASE c.relkind
                    WHEN 'm' THEN 'materialized_view'
                    WHEN 'v' THEN 'view'
                    WHEN 'f' THEN 'foreign_table'
                    ELSE 'table'
                END AS kind,
                CASE
                    WHEN c.relkind IN ('v', 'm') THEN pg_get_viewdef(c.oid, true)
                    WHEN c.relkind = 'f' THEN fs.srvname
                    ELSE NULL
                END AS extra_info
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            LEFT JOIN pg_foreign_table ft ON ft.ftrelid = c.oid AND c.relkind = 'f'
            LEFT JOIN pg_foreign_server fs ON fs.oid = ft.ftserver
            WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f')
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
              AND n.nspname NOT LIKE 'pg_temp%'
            ORDER BY
                CASE c.relkind
                    WHEN 'r' THEN 0
                    WHEN 'p' THEN 0
                    WHEN 'f' THEN 1
                    WHEN 'v' THEN 2
                    ELSE 3
                END,
                CASE WHEN n.nspname = 'public' THEN 0 ELSE 1 END,
                n.nspname,
                c.relname
        ";
        let rel_rows = client
            .query(rel_sql, &[])
            .map_err(|err| map_pg_error(rel_sql, err))?;

        let mut objects = Vec::new();
        let mut tables = Vec::new();
        let mut table_indices: HashMap<String, usize> = HashMap::new();
        let mut foreign_table_servers: HashMap<String, String> = HashMap::new();

        for row in &rel_rows {
            let schema_name: String = row.get(0);
            let object_name: String = row.get(1);
            let kind: String = row.get(2);
            let extra_info: Option<String> = row.get(3);
            let display_name = format_qualified_name(&schema_name, &object_name);

            if kind == "view" {
                objects.push(SchemaObject {
                    name: display_name.clone(),
                    object_type: SchemaObjectType::View,
                    table_name: None,
                    detail: None,
                    sql: extra_info.map(|def| format!("CREATE VIEW {display_name} AS\n{def}")),
                });
            } else if kind == "materialized_view" {
                objects.push(SchemaObject {
                    name: display_name.clone(),
                    object_type: SchemaObjectType::MaterializedView,
                    table_name: None,
                    detail: Some("materialized".to_string()),
                    sql: extra_info
                        .map(|def| format!("CREATE MATERIALIZED VIEW {display_name} AS\n{def}")),
                });
            } else if kind == "foreign_table" {
                let server = extra_info.unwrap_or_else(|| "foreign".to_string());
                foreign_table_servers.insert(display_name.clone(), server.clone());
                objects.push(SchemaObject {
                    name: display_name,
                    object_type: SchemaObjectType::ForeignTable,
                    table_name: None,
                    detail: Some(server),
                    sql: None,
                });
            } else {
                let idx = tables.len();
                table_indices.insert(display_name.clone(), idx);
                tables.push(TableSchema {
                    name: display_name.clone(),
                    columns: Vec::new(),
                    foreign_keys: Vec::new(),
                });
                objects.push(SchemaObject {
                    name: display_name,
                    object_type: SchemaObjectType::Table,
                    table_name: None,
                    detail: None,
                    sql: None,
                });
            }
        }

        // 2. Columns & primary keys (using pg_catalog.format_type so enum/domain names resolve instead of USER-DEFINED)
        let cols_sql = "
            SELECT
                n.nspname AS table_schema,
                cl.relname AS table_name,
                att.attname AS column_name,
                pg_catalog.format_type(att.atttypid, att.atttypmod) AS data_type,
                att.attnotnull AS not_null,
                pg_catalog.pg_get_expr(def.adbin, def.adrelid) AS column_default,
                COALESCE(pk.pk_pos, 0) AS pk_position
            FROM pg_attribute att
            JOIN pg_class cl ON cl.oid = att.attrelid
            JOIN pg_namespace n ON n.oid = cl.relnamespace
            LEFT JOIN pg_attrdef def ON def.adrelid = cl.oid AND def.adnum = att.attnum
            LEFT JOIN LATERAL (
                SELECT idx_pos.ord::int AS pk_pos
                FROM pg_index idx
                CROSS JOIN LATERAL unnest(idx.indkey) WITH ORDINALITY AS idx_pos(attnum, ord)
                WHERE idx.indrelid = cl.oid
                  AND idx.indisprimary
                  AND idx_pos.attnum = att.attnum
                LIMIT 1
            ) pk ON TRUE
            WHERE cl.relkind IN ('r', 'p', 'f')
              AND att.attnum > 0
              AND NOT att.attisdropped
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
              AND n.nspname NOT LIKE 'pg_temp%'
            ORDER BY n.nspname, cl.relname, att.attnum
        ";
        let col_rows = client
            .query(cols_sql, &[])
            .map_err(|err| map_pg_error(cols_sql, err))?;

        let mut foreign_table_cols: HashMap<String, Vec<String>> = HashMap::new();
        for row in &col_rows {
            let schema_name: String = row.get(0);
            let table_name: String = row.get(1);
            let col_name: String = row.get(2);
            let data_type: String = row.get(3);
            let not_null: bool = row.get(4);
            let default_value: Option<String> = row.get(5);
            let pk_position: i32 = row.get(6);
            let full_name = format_qualified_name(&schema_name, &table_name);
            if let Some(&idx) = table_indices.get(&full_name) {
                tables[idx].columns.push(ColumnMetadata {
                    name: col_name,
                    data_type,
                    not_null,
                    default_value,
                    primary_key_position: pk_position,
                });
            } else if foreign_table_servers.contains_key(&full_name) {
                let mut col_line = format!("    {col_name} {data_type}");
                if not_null {
                    col_line.push_str(" NOT NULL");
                }
                foreign_table_cols
                    .entry(full_name)
                    .or_default()
                    .push(col_line);
            }
        }

        load_pg_foreign_keys_and_ddl(
            &mut client,
            &mut tables,
            &table_indices,
            &mut objects,
            &foreign_table_cols,
            &foreign_table_servers,
        )?;
        load_pg_objects(&mut client, &mut objects)?;
        let types = load_pg_custom_types(&mut client, &mut objects)?;

        Ok(SchemaSnapshot {
            schemas,
            objects,
            tables,
            types,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualifies_and_splits_postgres_table_names() {
        assert_eq!(split_qualified_name("users"), ("public", "users"));
        assert_eq!(
            split_qualified_name("analytics.events"),
            ("analytics", "events")
        );
        assert_eq!(format_qualified_name("public", "users"), "users");
        assert_eq!(
            format_qualified_name("analytics", "events"),
            "analytics.events"
        );
        assert_eq!(
            quote_pg_qualified("analytics.events"),
            "\"analytics\".\"events\""
        );
    }
}
