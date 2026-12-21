use super::format_qualified_name;
use crate::db::error::DbResult;
use crate::db::postgres::connection::map_pg_error;
use crate::db::schema::{CustomTypeKind, CustomTypeSchema, SchemaObject, SchemaObjectType};
use postgres::Client;

pub(super) fn load_pg_custom_types(
    client: &mut Client,
    objects: &mut Vec<SchemaObject>,
) -> DbResult<Vec<CustomTypeSchema>> {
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

    Ok(types)
}
