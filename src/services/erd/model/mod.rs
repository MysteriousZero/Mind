mod builder;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

pub use builder::build_erd_model;

use std::collections::HashSet;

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
