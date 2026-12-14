use crate::db::metadata::{ColumnMetadata, ForeignKeyMetadata};

#[derive(Debug, Clone)]
pub struct SchemaObject {
    pub name: String,
    pub object_type: SchemaObjectType,
    pub table_name: Option<String>,
    pub detail: Option<String>,
    pub sql: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaObjectType {
    Table,
    ForeignTable,
    View,
    MaterializedView,
    Index,
    Trigger,
    Function,
    Procedure,
    Sequence,
    Type,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomTypeKind {
    Enum,
    Domain,
    Composite,
    Range,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomTypeSchema {
    pub name: String,
    pub schema_name: String,
    pub raw_name: String,
    pub kind: CustomTypeKind,
    pub enum_values: Vec<String>,
    pub detail: Option<String>,
    pub sql: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TableSchema {
    pub name: String,
    pub columns: Vec<ColumnMetadata>,
    pub foreign_keys: Vec<ForeignKeyMetadata>,
}

#[derive(Debug, Clone, Default)]
pub struct SchemaSnapshot {
    pub schemas: Vec<String>,
    pub objects: Vec<SchemaObject>,
    pub tables: Vec<TableSchema>,
    pub types: Vec<CustomTypeSchema>,
}

impl SchemaSnapshot {
    /// Splits a qualified or default-schema object name into `(schema_name, unqualified_name)`.
    /// Ignores dots inside function/procedure argument lists like `my_fn(x billing.currency)`.
    pub fn split_qualified_name(name: &str) -> (&str, &str) {
        let head = name.split('(').next().unwrap_or(name);
        if let Some((schema, _)) = head.split_once('.') {
            let raw = &name[schema.len() + 1..];
            (schema, raw)
        } else {
            ("public", name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SchemaSnapshot;

    #[test]
    fn splits_qualified_names_without_splitting_argument_types() {
        assert_eq!(
            SchemaSnapshot::split_qualified_name("users"),
            ("public", "users")
        );
        assert_eq!(
            SchemaSnapshot::split_qualified_name("analytics.events"),
            ("analytics", "events")
        );
        assert_eq!(
            SchemaSnapshot::split_qualified_name("calc(x billing.currency)"),
            ("public", "calc(x billing.currency)")
        );
        assert_eq!(
            SchemaSnapshot::split_qualified_name("analytics.calc(x billing.currency)"),
            ("analytics", "calc(x billing.currency)")
        );
    }
}
