use super::connection::{PostgresDatabase, map_pg_error};
use crate::db::error::DbResult;
use crate::db::metadata::{ColumnMetadata, ForeignKeyMetadata};
use crate::db::schema::{
    CustomTypeKind, CustomTypeSchema, SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema,
};
use std::collections::HashMap;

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

        // 3. Foreign keys
        let fk_sql = "
            SELECT
                ns_from.nspname AS from_schema,
                cl_from.relname AS from_table,
                con.oid::bigint AS fk_id,
                fk_cols.ord::int AS seq,
                att_from.attname AS from_col,
                ns_to.nspname AS to_schema,
                cl_to.relname AS to_table,
                att_to.attname AS to_col,
                con.confupdtype::text AS on_update_code,
                con.confdeltype::text AS on_delete_code
            FROM pg_constraint con
            JOIN pg_class cl_from ON cl_from.oid = con.conrelid
            JOIN pg_namespace ns_from ON ns_from.oid = cl_from.relnamespace
            JOIN pg_class cl_to ON cl_to.oid = con.confrelid
            JOIN pg_namespace ns_to ON ns_to.oid = cl_to.relnamespace
            CROSS JOIN LATERAL unnest(con.conkey, con.confkey)
                WITH ORDINALITY AS fk_cols(from_attnum, to_attnum, ord)
            JOIN pg_attribute att_from
                ON att_from.attrelid = cl_from.oid AND att_from.attnum = fk_cols.from_attnum
            JOIN pg_attribute att_to
                ON att_to.attrelid = cl_to.oid AND att_to.attnum = fk_cols.to_attnum
            WHERE con.contype = 'f'
              AND ns_from.nspname NOT IN ('pg_catalog', 'information_schema')
              AND ns_from.nspname NOT LIKE 'pg_toast%'
            ORDER BY ns_from.nspname, cl_from.relname, con.oid, fk_cols.ord
        ";
        let fk_rows = client
            .query(fk_sql, &[])
            .map_err(|err| map_pg_error(fk_sql, err))?;

        for row in &fk_rows {
            let from_schema: String = row.get(0);
            let from_table: String = row.get(1);
            let full_from = format_qualified_name(&from_schema, &from_table);
            if let Some(&idx) = table_indices.get(&full_from) {
                let to_schema: String = row.get(5);
                let to_table: String = row.get(6);
                let fk_id: i64 = row.get(2);
                let on_update_code: String = row.get(8);
                let on_delete_code: String = row.get(9);
                tables[idx].foreign_keys.push(ForeignKeyMetadata {
                    id: fk_id as i32,
                    sequence: row.get::<_, i32>(3) - 1,
                    referenced_table: format_qualified_name(&to_schema, &to_table),
                    from_column: row.get(4),
                    to_column: Some(row.get(7)),
                    on_update: pg_fk_action(&on_update_code).to_string(),
                    on_delete: pg_fk_action(&on_delete_code).to_string(),
                });
            }
        }

        // Synthesize readable DDL for table and foreign table objects.
        for obj in &mut objects {
            if obj.object_type == SchemaObjectType::Table
                && let Some(&idx) = table_indices.get(&obj.name)
            {
                let cols: Vec<String> = tables[idx]
                    .columns
                    .iter()
                    .map(|c| {
                        let mut parts = vec![format!("{} {}", c.name, c.data_type)];
                        if c.not_null {
                            parts.push("NOT NULL".to_string());
                        }
                        if c.primary_key_position > 0 {
                            parts.push("PRIMARY KEY".to_string());
                        }
                        format!("    {}", parts.join(" "))
                    })
                    .collect();
                obj.sql = Some(format!(
                    "CREATE TABLE {} (\n{}\n);",
                    obj.name,
                    cols.join(",\n")
                ));
            } else if obj.object_type == SchemaObjectType::ForeignTable {
                let cols = foreign_table_cols
                    .get(&obj.name)
                    .map(|c| c.join(",\n"))
                    .unwrap_or_default();
                let server = foreign_table_servers
                    .get(&obj.name)
                    .map(String::as_str)
                    .unwrap_or("foreign");
                obj.sql = Some(format!(
                    "CREATE FOREIGN TABLE {} (\n{}\n)\nSERVER {};",
                    obj.name, cols, server
                ));
            }
        }

        // 4. Indexes
        let idx_sql = "
            SELECT schemaname, tablename, indexname, indexdef
            FROM pg_indexes
            WHERE schemaname NOT IN ('pg_catalog', 'information_schema')
              AND schemaname NOT LIKE 'pg_toast%'
            ORDER BY schemaname, tablename, indexname
        ";
        let idx_rows = client
            .query(idx_sql, &[])
            .map_err(|err| map_pg_error(idx_sql, err))?;
        for row in &idx_rows {
            let schema_name: String = row.get(0);
            let table_name: String = row.get(1);
            let index_name: String = row.get(2);
            let index_def: String = row.get(3);
            objects.push(SchemaObject {
                name: format_qualified_name(&schema_name, &index_name),
                object_type: SchemaObjectType::Index,
                table_name: Some(format_qualified_name(&schema_name, &table_name)),
                detail: None,
                sql: Some(index_def),
            });
        }

        // 5. Triggers
        let trg_sql = "
            SELECT
                n.nspname AS schema_name,
                c.relname AS table_name,
                t.tgname AS trigger_name,
                pg_get_triggerdef(t.oid, true) AS trigger_def
            FROM pg_trigger t
            JOIN pg_class c ON c.oid = t.tgrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE NOT t.tgisinternal
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
            ORDER BY n.nspname, c.relname, t.tgname
        ";
        let trg_rows = client
            .query(trg_sql, &[])
            .map_err(|err| map_pg_error(trg_sql, err))?;
        for row in &trg_rows {
            let schema_name: String = row.get(0);
            let table_name: String = row.get(1);
            let trigger_name: String = row.get(2);
            let trigger_def: String = row.get(3);
            objects.push(SchemaObject {
                name: format_qualified_name(&schema_name, &trigger_name),
                object_type: SchemaObjectType::Trigger,
                table_name: Some(format_qualified_name(&schema_name, &table_name)),
                detail: None,
                sql: Some(trigger_def),
            });
        }

        // 6. Sequences
        let seq_sql = "
            SELECT
                schemaname,
                sequencename,
                data_type::text,
                start_value,
                min_value,
                max_value,
                increment_by,
                cycle
            FROM pg_sequences
            WHERE schemaname NOT IN ('pg_catalog', 'information_schema')
              AND schemaname NOT LIKE 'pg_toast%'
              AND schemaname NOT LIKE 'pg_temp%'
            ORDER BY
                CASE WHEN schemaname = 'public' THEN 0 ELSE 1 END,
                schemaname,
                sequencename
        ";
        let seq_rows = client
            .query(seq_sql, &[])
            .map_err(|err| map_pg_error(seq_sql, err))?;
        for row in &seq_rows {
            let schema_name: String = row.get(0);
            let seq_name: String = row.get(1);
            let data_type: String = row.get(2);
            let start_value: i64 = row.get(3);
            let min_value: i64 = row.get(4);
            let max_value: i64 = row.get(5);
            let increment_by: i64 = row.get(6);
            let cycle: bool = row.get(7);

            let display_name = format_qualified_name(&schema_name, &seq_name);
            let cycle_sql = if cycle { " CYCLE" } else { " NO CYCLE" };
            let ddl = format!(
                "CREATE SEQUENCE {display_name} AS {data_type}\n    INCREMENT BY {increment_by}\n    MINVALUE {min_value}\n    MAXVALUE {max_value}\n    START WITH {start_value}{cycle_sql};"
            );
            objects.push(SchemaObject {
                name: display_name,
                object_type: SchemaObjectType::Sequence,
                table_name: None,
                detail: Some(data_type),
                sql: Some(ddl),
            });
        }

        // 7. Functions & Stored Procedures
        let proc_sql = "
            SELECT
                n.nspname AS schema_name,
                p.proname AS func_name,
                p.prokind::text AS proc_kind,
                pg_catalog.pg_get_function_identity_arguments(p.oid) AS identity_args,
                COALESCE(pg_catalog.pg_get_function_result(p.oid), 'void') AS result_type,
                l.lanname AS lang_name,
                CASE
                    WHEN l.lanname IN ('sql', 'plpgsql') THEN pg_catalog.pg_get_functiondef(p.oid)
                    ELSE NULL
                END AS definition_sql
            FROM pg_proc p
            JOIN pg_namespace n ON n.oid = p.pronamespace
            JOIN pg_language l ON l.oid = p.prolang
            WHERE p.prokind IN ('f', 'p', 'w')
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
              AND n.nspname NOT LIKE 'pg_temp%'
            ORDER BY
                CASE WHEN n.nspname = 'public' THEN 0 ELSE 1 END,
                n.nspname,
                p.proname,
                identity_args
        ";
        let proc_rows = client
            .query(proc_sql, &[])
            .map_err(|err| map_pg_error(proc_sql, err))?;
        for row in &proc_rows {
            let schema_name: String = row.get(0);
            let raw_name: String = row.get(1);
            let proc_kind: String = row.get(2);
            let identity_args: String = row.get(3);
            let result_type: String = row.get(4);
            let lang_name: String = row.get(5);
            let definition_sql: Option<String> = row.get(6);

            let sig_name = format!("{raw_name}({identity_args})");
            let display_name = format_qualified_name(&schema_name, &sig_name);
            let is_procedure = proc_kind.trim() == "p";

            let fallback_sql = if is_procedure {
                format!("CREATE PROCEDURE {display_name}\nLANGUAGE {lang_name};")
            } else {
                format!(
                    "CREATE FUNCTION {display_name}\nRETURNS {result_type}\nLANGUAGE {lang_name};"
                )
            };

            objects.push(SchemaObject {
                name: display_name,
                object_type: if is_procedure {
                    SchemaObjectType::Procedure
                } else {
                    SchemaObjectType::Function
                },
                table_name: None,
                detail: Some(if is_procedure { lang_name } else { result_type }),
                sql: Some(definition_sql.unwrap_or(fallback_sql)),
            });
        }

        // 8. Custom types (enums, domains, composite types, ranges)
        let types_sql = "
            SELECT
                n.nspname AS schema_name,
                t.typname AS type_name,
                t.typtype::text AS type_kind,
                CASE
                    WHEN t.typbasetype <> 0 THEN pg_catalog.format_type(t.typbasetype, t.typtypmod)
                    ELSE NULL
                END AS base_type,
                COALESCE(
                    ARRAY(
                        SELECT e.enumlabel
                        FROM pg_enum e
                        WHERE e.enumtypid = t.oid
                        ORDER BY e.enumsortorder
                    ),
                    ARRAY[]::text[]
                ) AS enum_labels,
                COALESCE(
                    ARRAY(
                        SELECT a.attname || ' ' || pg_catalog.format_type(a.atttypid, a.atttypmod)
                        FROM pg_attribute a
                        WHERE t.typtype = 'c'
                          AND a.attrelid = t.typrelid
                          AND a.attnum > 0
                          AND NOT a.attisdropped
                        ORDER BY a.attnum
                    ),
                    ARRAY[]::text[]
                ) AS composite_fields
            FROM pg_type t
            JOIN pg_namespace n ON n.oid = t.typnamespace
            WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
              AND n.nspname NOT LIKE 'pg_temp%'
              AND (
                  t.typtype = 'e'
                  OR t.typtype = 'd'
                  OR t.typtype = 'r'
                  OR (
                      t.typtype = 'c'
                      AND EXISTS (
                          SELECT 1 FROM pg_class c
                          WHERE c.oid = t.typrelid AND c.relkind = 'c'
                      )
                  )
              )
            ORDER BY
                CASE WHEN n.nspname = 'public' THEN 0 ELSE 1 END,
                n.nspname,
                t.typname
        ";
        let type_rows = client
            .query(types_sql, &[])
            .map_err(|err| map_pg_error(types_sql, err))?;
        let mut types = Vec::with_capacity(type_rows.len());
        for row in &type_rows {
            let schema_name: String = row.get(0);
            let raw_name: String = row.get(1);
            let kind_code: String = row.get(2);
            let base_type: Option<String> = row.get(3);
            let enum_values: Vec<String> = row.get(4);
            let composite_fields: Vec<String> = row.get(5);

            let display_name = format_qualified_name(&schema_name, &raw_name);
            let kind = match kind_code.trim() {
                "e" => CustomTypeKind::Enum,
                "d" => CustomTypeKind::Domain,
                "c" => CustomTypeKind::Composite,
                "r" => CustomTypeKind::Range,
                other => CustomTypeKind::Other(other.to_string()),
            };

            let (detail, sql) = match &kind {
                CustomTypeKind::Enum => {
                    let labels_sql: Vec<String> = enum_values
                        .iter()
                        .map(|v| format!("    '{}'", v.replace('\'', "''")))
                        .collect();
                    let ddl = format!(
                        "CREATE TYPE {} AS ENUM (\n{}\n);",
                        display_name,
                        labels_sql.join(",\n")
                    );
                    (Some("enum".to_string()), Some(ddl))
                }
                CustomTypeKind::Domain => {
                    let base = base_type.as_deref().unwrap_or("any");
                    (
                        Some(format!("domain ({base})")),
                        Some(format!("CREATE DOMAIN {display_name} AS {base};")),
                    )
                }
                CustomTypeKind::Composite => {
                    let fields_sql: Vec<String> = composite_fields
                        .iter()
                        .map(|f| format!("    {f}"))
                        .collect();
                    let ddl = format!(
                        "CREATE TYPE {} AS (\n{}\n);",
                        display_name,
                        fields_sql.join(",\n")
                    );
                    (Some("composite".to_string()), Some(ddl))
                }
                CustomTypeKind::Range => (
                    Some("range".to_string()),
                    Some(format!("CREATE TYPE {display_name} AS RANGE (...);")),
                ),
                CustomTypeKind::Other(label) => (Some(label.clone()), None),
            };

            objects.push(SchemaObject {
                name: display_name.clone(),
                object_type: SchemaObjectType::Type,
                table_name: None,
                detail: detail.clone(),
                sql: sql.clone(),
            });

            types.push(CustomTypeSchema {
                name: display_name,
                schema_name,
                raw_name,
                kind,
                enum_values,
                detail,
                sql,
            });
        }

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
