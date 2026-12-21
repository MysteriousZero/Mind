use super::{format_qualified_name, pg_fk_action};
use crate::db::error::DbResult;
use crate::db::metadata::ForeignKeyMetadata;
use crate::db::postgres::connection::map_pg_error;
use crate::db::schema::{SchemaObject, SchemaObjectType, TableSchema};
use postgres::Client;
use std::collections::HashMap;

pub(super) fn load_pg_foreign_keys_and_ddl(
    client: &mut Client,
    tables: &mut [TableSchema],
    table_indices: &HashMap<String, usize>,
    objects: &mut [SchemaObject],
    foreign_table_cols: &HashMap<String, Vec<String>>,
    foreign_table_servers: &HashMap<String, String>,
) -> DbResult<()> {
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
    for obj in objects.iter_mut() {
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

    Ok(())
}

pub(super) fn load_pg_objects(
    client: &mut Client,
    objects: &mut Vec<SchemaObject>,
) -> DbResult<()> {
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
            format!("CREATE FUNCTION {display_name}\nRETURNS {result_type}\nLANGUAGE {lang_name};")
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

    Ok(())
}
