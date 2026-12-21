use super::*;

use super::{CompletionKind, suggest_completions};
use crate::db::metadata::ColumnMetadata;
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};

pub(super) fn sample_schema() -> SchemaSnapshot {
    SchemaSnapshot {
        schemas: vec![],
        objects: vec![
            SchemaObject {
                name: "users".to_string(),
                object_type: SchemaObjectType::Table,
                table_name: Some("users".to_string()),
                detail: None,
                sql: None,
            },
            SchemaObject {
                name: "orders".to_string(),
                object_type: SchemaObjectType::Table,
                table_name: Some("orders".to_string()),
                detail: None,
                sql: None,
            },
            SchemaObject {
                name: "active_users".to_string(),
                object_type: SchemaObjectType::View,
                table_name: Some("active_users".to_string()),
                detail: None,
                sql: None,
            },
        ],
        tables: vec![
            TableSchema {
                name: "users".to_string(),
                columns: vec![
                    ColumnMetadata {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        not_null: true,
                        default_value: None,
                        primary_key_position: 1,
                    },
                    ColumnMetadata {
                        name: "email".to_string(),
                        data_type: "TEXT".to_string(),
                        not_null: true,
                        default_value: None,
                        primary_key_position: 0,
                    },
                ],
                foreign_keys: vec![],
            },
            TableSchema {
                name: "orders".to_string(),
                columns: vec![
                    ColumnMetadata {
                        name: "order_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        not_null: true,
                        default_value: None,
                        primary_key_position: 1,
                    },
                    ColumnMetadata {
                        name: "total_cents".to_string(),
                        data_type: "INTEGER".to_string(),
                        not_null: false,
                        default_value: None,
                        primary_key_position: 0,
                    },
                ],
                foreign_keys: vec![],
            },
        ],
        types: vec![],
    }
}

#[test]
fn suggests_tables_and_views_after_from() {
    let schema = sample_schema();
    let sql = "SELECT * FROM ";
    let res = suggest_completions(SqlDialect::Sqlite, sql, sql.len(), Some(&schema));
    let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
    assert!(labels.contains(&"users"));
    assert!(labels.contains(&"orders"));
    assert!(labels.contains(&"active_users"));
    assert_eq!(res.items[0].kind, CompletionKind::Table);
}

#[test]
fn suggests_columns_for_qualified_table_alias_even_when_from_follows_cursor() {
    let schema = sample_schema();
    let sql = "SELECT u. FROM users AS u JOIN orders o ON o.order_id = u.id";
    let cursor = "SELECT u.".len();
    let res = suggest_completions(SqlDialect::Sqlite, sql, cursor, Some(&schema));
    let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, vec!["email", "id"]);
    assert!(
        res.items
            .iter()
            .any(|i| i.label == "id" && i.is_primary_key)
    );
}

#[test]
fn ranks_in_scope_columns_above_keywords_and_functions_in_where() {
    let schema = sample_schema();
    let sql = "SELECT * FROM orders WHERE tot";
    let res = suggest_completions(SqlDialect::Sqlite, sql, sql.len(), Some(&schema));
    assert_eq!(res.items[0].label, "total_cents");
    assert_eq!(res.items[0].kind, CompletionKind::Column);
    assert!(
        res.items
            .iter()
            .any(|i| i.label == "TOTAL" && i.kind == CompletionKind::Function)
    );
}

#[test]
fn ignores_cursor_inside_comments_and_string_literals() {
    let schema = sample_schema();
    let in_str = "SELECT * FROM users WHERE email = 'us";
    assert!(
        suggest_completions(SqlDialect::Sqlite, in_str, in_str.len(), Some(&schema))
            .items
            .is_empty()
    );

    let in_comment = "SELECT * FROM -- us";
    assert!(
        suggest_completions(
            SqlDialect::Sqlite,
            in_comment,
            in_comment.len(),
            Some(&schema)
        )
        .items
        .is_empty()
    );
}

#[test]
fn ignores_cursor_inside_postgres_dollar_quotes() {
    let schema = sample_schema();
    let sql = "DO $$ BEGIN SELECT * FROM us";
    assert!(
        suggest_completions(SqlDialect::PostgreSql, sql, sql.len(), Some(&schema))
            .items
            .is_empty()
    );
}

#[test]
fn suggests_statement_start_keywords() {
    let schema = sample_schema();
    let sql = "sel";
    let res = suggest_completions(SqlDialect::Sqlite, sql, sql.len(), Some(&schema));
    assert_eq!(res.items[0].label, "SELECT");
    assert_eq!(res.items[0].kind, CompletionKind::Keyword);
}

#[test]
fn suggests_clause_keywords_after_from_table() {
    let schema = sample_schema();
    let sql = "SELECT * FROM orders wh";
    let res = suggest_completions(SqlDialect::Sqlite, sql, sql.len(), Some(&schema));
    assert_eq!(res.items[0].label, "WHERE");
    assert_eq!(res.items[0].kind, CompletionKind::Keyword);
}

#[path = "tests_dialects.rs"]
mod tests_dialects;
