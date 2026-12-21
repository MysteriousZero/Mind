use super::super::*;
use super::sample_schema;
use crate::db::schema::TableSchema;

#[test]
fn suggests_dialect_specific_keywords_and_functions() {
    let schema = sample_schema();

    let pg_kw = suggest_completions(
        SqlDialect::PostgreSql,
        "SELECT * FROM users WHERE name il",
        "SELECT * FROM users WHERE name il".len(),
        Some(&schema),
    );
    assert!(
        pg_kw
            .items
            .iter()
            .any(|i| i.label == "ILIKE" && i.kind == CompletionKind::Keyword)
    );
    assert!(pg_kw.items.iter().all(|i| i.label != "GLOB"));

    let pg_fn = suggest_completions(
        SqlDialect::PostgreSql,
        "SELECT jsonb_",
        "SELECT jsonb_".len(),
        Some(&schema),
    );
    assert!(
        pg_fn
            .items
            .iter()
            .any(|i| i.label == "JSONB_BUILD_OBJECT" && i.kind == CompletionKind::Function)
    );

    let sqlite_kw = suggest_completions(SqlDialect::Sqlite, "pra", "pra".len(), Some(&schema));
    assert!(
        sqlite_kw
            .items
            .iter()
            .any(|i| i.label == "PRAGMA" && i.kind == CompletionKind::Keyword)
    );

    let pg_no_pragma =
        suggest_completions(SqlDialect::PostgreSql, "pra", "pra".len(), Some(&schema));
    assert!(pg_no_pragma.items.iter().all(|i| i.label != "PRAGMA"));
}

#[test]
fn suggests_non_public_schema_aliases_type_aliases_and_custom_types() {
    use crate::db::schema::{CustomTypeKind, CustomTypeSchema};

    let mut schema = sample_schema();
    schema.schemas = vec!["public".to_string(), "billing".to_string()];
    schema.tables.push(TableSchema {
        name: "billing.invoices".to_string(),
        columns: vec![ColumnMetadata {
            name: "invoice_total".to_string(),
            data_type: "numeric".to_string(),
            not_null: true,
            default_value: None,
            primary_key_position: 1,
        }],
        foreign_keys: vec![],
    });
    schema.types = vec![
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
            kind: CustomTypeKind::Domain,
            enum_values: vec![],
            detail: Some("domain (text)".to_string()),
            sql: None,
        },
    ];

    let alias_sql = "SELECT i.inv FROM billing.invoices AS i;";
    let alias_cursor = alias_sql.find("inv").unwrap() + 3;
    let alias_res = suggest_completions(
        SqlDialect::PostgreSql,
        alias_sql,
        alias_cursor,
        Some(&schema),
    );
    assert!(
        alias_res
            .items
            .iter()
            .any(|i| i.label == "invoice_total" && i.kind == CompletionKind::Column)
    );

    let cast_sql = "SELECT id::ord";
    let cast_res = suggest_completions(
        SqlDialect::PostgreSql,
        cast_sql,
        cast_sql.len(),
        Some(&schema),
    );
    assert_eq!(cast_res.items[0].label, "order_status");
    assert_eq!(cast_res.items[0].kind, CompletionKind::Type);

    let domain_sql = "SELECT id::billing.curr";
    let domain_res = suggest_completions(
        SqlDialect::PostgreSql,
        domain_sql,
        domain_sql.len(),
        Some(&schema),
    );
    assert!(
        domain_res
            .items
            .iter()
            .any(|i| i.label == "currency" && i.kind == CompletionKind::Type)
    );

    let type_alias_sql = "SELECT id::int";
    let type_alias_res = suggest_completions(
        SqlDialect::PostgreSql,
        type_alias_sql,
        type_alias_sql.len(),
        Some(&schema),
    );
    assert!(
        type_alias_res
            .items
            .iter()
            .any(|i| i.label == "INT4" && i.kind == CompletionKind::Keyword)
    );
}

#[test]
fn mysql_completes_backtick_qualified_columns_and_functions() {
    let schema = sample_schema();
    let sql = "SELECT `users`. FROM users";
    let cursor = "SELECT `users`.".len();
    let res = suggest_completions(SqlDialect::MySql, sql, cursor, Some(&schema));
    assert!(
        res.items
            .iter()
            .any(|i| i.label == "email" && i.kind == CompletionKind::Column)
    );

    let fn_res = suggest_completions(SqlDialect::MySql, "SELECT ifn", 10, Some(&schema));
    assert!(
        fn_res
            .items
            .iter()
            .any(|i| i.label == "IFNULL" && i.kind == CompletionKind::Function)
    );
}
