mod format;
mod statements;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

pub use format::format_mql;
pub use statements::{mql_statement_at_offset, resolve_mql_definition, split_mql_statement_spans};

use crate::db::mongodb::parse_mql_diagnostic;
use crate::db::schema::SchemaSnapshot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MqlDiagnostic {
    pub offset: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MqlCompletionItem {
    pub label: String,
    pub insert_text: String,
    pub detail: String,
}

/// Clean extension point for a future external MQL Language Server (LSP).
pub trait MqlLanguageProvider {
    fn validate(&self, source: &str) -> Vec<MqlDiagnostic>;
    fn format(&self, source: &str) -> String;
    fn complete(&self, prefix: &str, schema: Option<&SchemaSnapshot>) -> Vec<MqlCompletionItem>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BuiltinMqlLanguageProvider;

impl MqlLanguageProvider for BuiltinMqlLanguageProvider {
    fn validate(&self, source: &str) -> Vec<MqlDiagnostic> {
        validate_mql(source)
    }

    fn format(&self, source: &str) -> String {
        format_mql(source)
    }

    fn complete(&self, prefix: &str, schema: Option<&SchemaSnapshot>) -> Vec<MqlCompletionItem> {
        suggest_mql_completions(prefix, schema)
    }
}

pub fn validate_mql(source: &str) -> Vec<MqlDiagnostic> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    match parse_mql_diagnostic(source) {
        Ok(()) => Vec::new(),
        Err((offset, message)) => vec![MqlDiagnostic { offset, message }],
    }
}

const MQL_METHODS: &[(&str, &str, &str)] = &[
    ("find", "find({})", "Query documents"),
    ("findOne", "findOne({})", "Find first matching document"),
    (
        "countDocuments",
        "countDocuments({})",
        "Count matching documents",
    ),
    (
        "estimatedDocumentCount",
        "estimatedDocumentCount()",
        "Fast metadata count",
    ),
    (
        "distinct",
        "distinct(\"field\", {})",
        "Distinct field values",
    ),
    ("aggregate", "aggregate([])", "Aggregation pipeline"),
    ("insertOne", "insertOne({})", "Insert single document"),
    ("insertMany", "insertMany([])", "Insert multiple documents"),
    (
        "updateOne",
        "updateOne({}, {\"$set\": {}})",
        "Update single document",
    ),
    (
        "updateMany",
        "updateMany({}, {\"$set\": {}})",
        "Update matching documents",
    ),
    ("deleteOne", "deleteOne({})", "Delete single document"),
    ("deleteMany", "deleteMany({})", "Delete matching documents"),
    (
        "explain",
        "explain(\"executionStats\").find({})",
        "Explain query plan",
    ),
    ("createIndex", "createIndex({\"field\": 1})", "Create index"),
    ("dropIndex", "dropIndex(\"name\")", "Drop index"),
];

pub fn suggest_mql_completions(
    prefix: &str,
    schema: Option<&SchemaSnapshot>,
) -> Vec<MqlCompletionItem> {
    let needle = prefix.trim().to_ascii_lowercase();
    let mut items = Vec::new();

    if let Some(snap) = schema {
        for table in &snap.tables {
            if needle.is_empty() || table.name.to_ascii_lowercase().starts_with(&needle) {
                items.push(MqlCompletionItem {
                    label: table.name.clone(),
                    insert_text: format_mql_collection_member(&table.name),
                    detail: "Collection".into(),
                });
            }
        }
    }

    for &(name, snippet, detail) in MQL_METHODS {
        if needle.is_empty() || name.to_ascii_lowercase().starts_with(&needle) {
            items.push(MqlCompletionItem {
                label: name.into(),
                insert_text: snippet.into(),
                detail: detail.into(),
            });
        }
    }

    items
}

fn is_valid_mql_ident(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == b'_' || first == b'$')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
}

fn format_mql_collection_member(name: &str) -> String {
    if is_valid_mql_ident(name) {
        name.to_string()
    } else {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    }
}
