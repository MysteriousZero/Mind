use crate::db::metadata::ForeignKeyMetadata;
use crate::db::schema::{CustomTypeKind, CustomTypeSchema, SchemaSnapshot, TableSchema};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const ENUM_NODE_PREFIX: &str = "enum:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErdColumn {
    pub name: String,
    pub data_type: String,
    pub is_pk: bool,
    pub is_fk: bool,
    pub not_null: bool,
    pub enum_type_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErdTable {
    pub name: String,
    pub schema_name: Option<String>,
    pub columns: Vec<ErdColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErdEnum {
    pub name: String,
    pub schema_name: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErdEnumUsage {
    pub table_name: String,
    pub column_name: String,
    pub enum_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErdCardinality {
    ManyToOne,
    OneToOne,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErdRelationship {
    pub id: usize,
    pub from_table: String,
    pub from_columns: Vec<String>,
    pub to_table: String,
    pub to_columns: Vec<String>,
    pub on_delete: String,
    pub on_update: String,
    pub is_self_referential: bool,
    pub cardinality: ErdCardinality,
}

#[derive(Debug, Clone, Default)]
pub struct ErdModel {
    pub schemas: Vec<String>,
    pub tables: Vec<ErdTable>,
    pub enums: Vec<ErdEnum>,
    pub relationships: Vec<ErdRelationship>,
    pub enum_usages: Vec<ErdEnumUsage>,
}

impl ErdModel {
    pub fn enum_node_key(enum_name: &str) -> String {
        format!("{ENUM_NODE_PREFIX}{enum_name}")
    }

    pub fn table(&self, name: &str) -> Option<&ErdTable> {
        self.tables.iter().find(|t| t.name == name)
    }

    pub fn enum_by_node_key(&self, key: &str) -> Option<&ErdEnum> {
        let name = key.strip_prefix(ENUM_NODE_PREFIX)?;
        self.enums.iter().find(|e| e.name == name)
    }

    pub fn column_row_index(&self, table_name: &str, col_name: &str) -> Option<usize> {
        let table = self.table(table_name)?;
        table
            .columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(col_name))
    }

    pub fn filtered(&self, schema_filter: Option<&str>, include_enums: bool) -> Self {
        let tables: Vec<ErdTable> = self
            .tables
            .iter()
            .filter(|t| match schema_filter {
                Some(schema) => t.schema_name.as_deref() == Some(schema),
                None => true,
            })
            .cloned()
            .collect();

        let visible_tables: HashSet<&str> = tables.iter().map(|t| t.name.as_str()).collect();

        let relationships: Vec<ErdRelationship> = self
            .relationships
            .iter()
            .filter(|r| {
                visible_tables.contains(r.from_table.as_str())
                    && visible_tables.contains(r.to_table.as_str())
            })
            .cloned()
            .collect();

        let used_enums: HashSet<&str> = if include_enums {
            tables
                .iter()
                .flat_map(|t| t.columns.iter())
                .filter_map(|c| c.enum_type_name.as_deref())
                .collect()
        } else {
            HashSet::new()
        };

        let enums: Vec<ErdEnum> = if include_enums {
            self.enums
                .iter()
                .filter(|e| match schema_filter {
                    Some(schema) => e.schema_name == schema || used_enums.contains(e.name.as_str()),
                    None => true,
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        let visible_enums: HashSet<&str> = enums.iter().map(|e| e.name.as_str()).collect();
        let enum_usages: Vec<ErdEnumUsage> = if include_enums {
            self.enum_usages
                .iter()
                .filter(|u| {
                    visible_tables.contains(u.table_name.as_str())
                        && visible_enums.contains(u.enum_name.as_str())
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        Self {
            schemas: self.schemas.clone(),
            tables,
            enums,
            relationships,
            enum_usages,
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::{ErdCardinality, build_erd_model};
    use crate::db::metadata::{ColumnMetadata, ForeignKeyMetadata};
    use crate::db::schema::{SchemaSnapshot, TableSchema};

    fn col(name: &str, ty: &str, pk: i32, nn: bool) -> ColumnMetadata {
        ColumnMetadata {
            name: name.to_string(),
            data_type: ty.to_string(),
            not_null: nn,
            default_value: None,
            primary_key_position: pk,
        }
    }

    #[test]
    fn resolves_composite_self_ref_and_implicit_pk_relationships() {
        let snapshot = SchemaSnapshot {
            schemas: vec![],
            objects: vec![],
            tables: vec![
                TableSchema {
                    name: "users".to_string(),
                    columns: vec![
                        col("id", "INTEGER", 1, true),
                        col("manager_id", "INTEGER", 0, false),
                    ],
                    foreign_keys: vec![ForeignKeyMetadata {
                        id: 0,
                        sequence: 0,
                        referenced_table: "users".to_string(),
                        from_column: "manager_id".to_string(),
                        to_column: None,
                        on_update: "NO ACTION".to_string(),
                        on_delete: "SET NULL".to_string(),
                    }],
                },
                TableSchema {
                    name: "profiles".to_string(),
                    columns: vec![
                        col("user_id", "INTEGER", 1, true),
                        col("bio", "TEXT", 0, false),
                    ],
                    foreign_keys: vec![ForeignKeyMetadata {
                        id: 0,
                        sequence: 0,
                        referenced_table: "users".to_string(),
                        from_column: "user_id".to_string(),
                        to_column: Some("id".to_string()),
                        on_update: "NO ACTION".to_string(),
                        on_delete: "CASCADE".to_string(),
                    }],
                },
                TableSchema {
                    name: "memberships".to_string(),
                    columns: vec![
                        col("org_id", "INTEGER", 1, true),
                        col("role_id", "INTEGER", 2, true),
                    ],
                    foreign_keys: vec![
                        ForeignKeyMetadata {
                            id: 3,
                            sequence: 1,
                            referenced_table: "roles".to_string(),
                            from_column: "role_id".to_string(),
                            to_column: Some("role_id".to_string()),
                            on_update: "NO ACTION".to_string(),
                            on_delete: "CASCADE".to_string(),
                        },
                        ForeignKeyMetadata {
                            id: 3,
                            sequence: 0,
                            referenced_table: "roles".to_string(),
                            from_column: "org_id".to_string(),
                            to_column: Some("org_id".to_string()),
                            on_update: "NO ACTION".to_string(),
                            on_delete: "CASCADE".to_string(),
                        },
                    ],
                },
                TableSchema {
                    name: "roles".to_string(),
                    columns: vec![
                        col("org_id", "INTEGER", 1, true),
                        col("role_id", "INTEGER", 2, true),
                    ],
                    foreign_keys: vec![],
                },
            ],
            types: vec![],
        };

        let erd = build_erd_model(&snapshot);
        assert_eq!(erd.relationships.len(), 3);

        let profiles_rel = erd
            .relationships
            .iter()
            .find(|r| r.from_table == "profiles")
            .expect("profiles rel");
        assert_eq!(profiles_rel.cardinality, ErdCardinality::OneToOne);

        let users_self = erd
            .relationships
            .iter()
            .find(|r| r.from_table == "users")
            .expect("self rel");
        assert!(users_self.is_self_referential);
        assert_eq!(users_self.to_columns, vec!["id"]);
        assert_eq!(users_self.cardinality, ErdCardinality::ManyToOne);

        let membership_rel = erd
            .relationships
            .iter()
            .find(|r| r.from_table == "memberships")
            .expect("composite rel");
        assert_eq!(membership_rel.from_columns, vec!["org_id", "role_id"]);
        assert_eq!(membership_rel.to_columns, vec!["org_id", "role_id"]);

        let users_tbl = erd.table("users").expect("users table");
        assert!(users_tbl.columns[1].is_fk);
    }

    #[test]
    fn links_postgres_enum_columns_and_filters_by_schema() {
        use crate::db::schema::{CustomTypeKind, CustomTypeSchema};

        let snapshot = SchemaSnapshot {
            schemas: vec!["public".to_string(), "billing".to_string()],
            objects: vec![],
            tables: vec![
                TableSchema {
                    name: "orders".to_string(),
                    columns: vec![
                        col("id", "bigint", 1, true),
                        col("status", "order_status", 0, true),
                    ],
                    foreign_keys: vec![],
                },
                TableSchema {
                    name: "billing.invoices".to_string(),
                    columns: vec![
                        col("id", "bigint", 1, true),
                        col("currency", "billing.currency", 0, true),
                    ],
                    foreign_keys: vec![],
                },
            ],
            types: vec![
                CustomTypeSchema {
                    name: "order_status".to_string(),
                    schema_name: "public".to_string(),
                    raw_name: "order_status".to_string(),
                    kind: CustomTypeKind::Enum,
                    enum_values: vec!["pending".to_string(), "paid".to_string()],
                    detail: Some("enum".to_string()),
                    sql: None,
                },
                CustomTypeSchema {
                    name: "billing.currency".to_string(),
                    schema_name: "billing".to_string(),
                    raw_name: "currency".to_string(),
                    kind: CustomTypeKind::Enum,
                    enum_values: vec!["USD".to_string(), "EUR".to_string()],
                    detail: Some("enum".to_string()),
                    sql: None,
                },
            ],
        };

        let erd = build_erd_model(&snapshot);
        assert_eq!(erd.enums.len(), 2);
        assert_eq!(erd.enum_usages.len(), 2);
        assert_eq!(
            erd.table("orders").unwrap().schema_name.as_deref(),
            Some("public")
        );
        assert_eq!(
            erd.table("billing.invoices")
                .unwrap()
                .schema_name
                .as_deref(),
            Some("billing")
        );

        let billing_only = erd.filtered(Some("billing"), true);
        assert_eq!(billing_only.tables.len(), 1);
        assert_eq!(billing_only.tables[0].name, "billing.invoices");
        assert_eq!(billing_only.enums.len(), 1);
        assert_eq!(billing_only.enums[0].name, "billing.currency");
    }
}
