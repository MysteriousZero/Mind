use super::{
    ErdCardinality, ErdColumn, ErdEnum, ErdEnumUsage, ErdModel, ErdRelationship, ErdTable,
};
use crate::db::metadata::ForeignKeyMetadata;
use crate::db::schema::{CustomTypeKind, CustomTypeSchema, SchemaSnapshot, TableSchema};
use std::collections::{BTreeMap, HashMap, HashSet};

fn resolve_enum_name<'a>(
    raw_col_type: &str,
    table_schema: Option<&str>,
    enums: &'a [CustomTypeSchema],
) -> Option<&'a str> {
    let cleaned = raw_col_type
        .trim()
        .trim_end_matches("[]")
        .trim()
        .trim_matches('"');
    if cleaned.is_empty() {
        return None;
    }

    if let Some(exact) = enums.iter().find(|e| e.name.eq_ignore_ascii_case(cleaned)) {
        return Some(exact.name.as_str());
    }

    if let Some(dot_stripped) = cleaned.strip_prefix("public.")
        && let Some(found) = enums
            .iter()
            .find(|e| e.schema_name == "public" && e.raw_name.eq_ignore_ascii_case(dot_stripped))
    {
        return Some(found.name.as_str());
    }

    if let Some(schema) = table_schema
        && let Some(found) = enums
            .iter()
            .find(|e| e.schema_name == schema && e.raw_name.eq_ignore_ascii_case(cleaned))
    {
        return Some(found.name.as_str());
    }

    enums
        .iter()
        .find(|e| e.raw_name.eq_ignore_ascii_case(cleaned))
        .map(|e| e.name.as_str())
}

pub fn build_erd_model(snapshot: &SchemaSnapshot) -> ErdModel {
    let table_by_lower: HashMap<String, &TableSchema> = snapshot
        .tables
        .iter()
        .map(|t| (t.name.to_ascii_lowercase(), t))
        .collect();

    let mut fk_columns_by_table: HashMap<String, HashSet<String>> = HashMap::new();
    let mut relationships = Vec::new();
    let mut next_rel_id = 1usize;

    let mut sorted_tables: Vec<&TableSchema> = snapshot.tables.iter().collect();
    sorted_tables.sort_by(|a, b| a.name.cmp(&b.name));

    for table in &sorted_tables {
        let mut groups: BTreeMap<i32, Vec<&ForeignKeyMetadata>> = BTreeMap::new();
        for fk in &table.foreign_keys {
            groups.entry(fk.id).or_default().push(fk);
        }

        let source_pks: HashSet<String> = table
            .columns
            .iter()
            .filter(|c| c.primary_key_position > 0)
            .map(|c| c.name.to_ascii_lowercase())
            .collect();

        for mut group in groups.into_values() {
            group.sort_by_key(|fk| fk.sequence);
            let Some(first) = group.first() else {
                continue;
            };
            let Some(target_table) =
                table_by_lower.get(&first.referenced_table.to_ascii_lowercase())
            else {
                continue;
            };

            let from_columns: Vec<String> = group
                .iter()
                .map(|fk| canonical_col_name(table, &fk.from_column))
                .collect();

            for col in &from_columns {
                fk_columns_by_table
                    .entry(table.name.clone())
                    .or_default()
                    .insert(col.to_ascii_lowercase());
            }

            let target_pks = ordered_pk_columns(target_table);
            let to_columns: Vec<String> = group
                .iter()
                .enumerate()
                .map(|(idx, fk)| match fk.to_column.as_deref() {
                    Some(col) if !col.is_empty() => canonical_col_name(target_table, col),
                    _ => target_pks
                        .get(idx)
                        .cloned()
                        .unwrap_or_else(|| "rowid".to_string()),
                })
                .collect();

            let is_one_to_one = !source_pks.is_empty()
                && from_columns.len() == source_pks.len()
                && from_columns
                    .iter()
                    .all(|col| source_pks.contains(&col.to_ascii_lowercase()));

            relationships.push(ErdRelationship {
                id: next_rel_id,
                from_table: table.name.clone(),
                from_columns,
                to_table: target_table.name.clone(),
                to_columns,
                on_delete: first.on_delete.clone(),
                on_update: first.on_update.clone(),
                is_self_referential: table.name.eq_ignore_ascii_case(&target_table.name),
                cardinality: if is_one_to_one {
                    ErdCardinality::OneToOne
                } else {
                    ErdCardinality::ManyToOne
                },
            });
            next_rel_id += 1;
        }
    }

    let enum_types: Vec<CustomTypeSchema> = snapshot
        .types
        .iter()
        .filter(|t| t.kind == CustomTypeKind::Enum)
        .cloned()
        .collect();
    let has_schemas = !snapshot.schemas.is_empty();
    let mut enum_usages = Vec::new();

    let tables = sorted_tables
        .into_iter()
        .map(|table| {
            let fk_set = fk_columns_by_table.get(&table.name);
            let schema_name = has_schemas.then(|| {
                SchemaSnapshot::split_qualified_name(&table.name)
                    .0
                    .to_string()
            });
            let columns = table
                .columns
                .iter()
                .map(|col| {
                    let enum_type_name =
                        resolve_enum_name(&col.data_type, schema_name.as_deref(), &enum_types)
                            .map(str::to_string);
                    if let Some(ref enum_name) = enum_type_name {
                        enum_usages.push(ErdEnumUsage {
                            table_name: table.name.clone(),
                            column_name: col.name.clone(),
                            enum_name: enum_name.clone(),
                        });
                    }
                    ErdColumn {
                        name: col.name.clone(),
                        data_type: if col.data_type.trim().is_empty() {
                            "ANY".to_string()
                        } else {
                            col.data_type.clone()
                        },
                        is_pk: col.primary_key_position > 0,
                        is_fk: fk_set
                            .is_some_and(|set| set.contains(&col.name.to_ascii_lowercase())),
                        not_null: col.not_null,
                        enum_type_name,
                    }
                })
                .collect();

            ErdTable {
                name: table.name.clone(),
                schema_name,
                columns,
            }
        })
        .collect();

    let enums = enum_types
        .into_iter()
        .map(|t| ErdEnum {
            name: t.name,
            schema_name: t.schema_name,
            values: t.enum_values,
        })
        .collect();

    ErdModel {
        schemas: snapshot.schemas.clone(),
        tables,
        enums,
        relationships,
        enum_usages,
    }
}

fn canonical_col_name(table: &TableSchema, name: &str) -> String {
    table
        .columns
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(name))
        .map(|c| c.name.clone())
        .unwrap_or_else(|| name.to_string())
}

fn ordered_pk_columns(table: &TableSchema) -> Vec<String> {
    let mut pks: Vec<_> = table
        .columns
        .iter()
        .filter(|c| c.primary_key_position > 0)
        .collect();
    pks.sort_by_key(|c| c.primary_key_position);
    pks.into_iter().map(|c| c.name.clone()).collect()
}
