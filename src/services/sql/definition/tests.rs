use super::*;

use super::{DefinitionTarget, resolve_definition};
use crate::db::metadata::ColumnMetadata;
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};

fn sample_schema() -> SchemaSnapshot {
    SchemaSnapshot {
        schemas: vec![],
        objects: vec![
            SchemaObject {
                name: "customers".to_string(),
                object_type: SchemaObjectType::Table,
                table_name: Some("customers".to_string()),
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
                name: "vip_customers".to_string(),
                object_type: SchemaObjectType::View,
                table_name: Some("vip_customers".to_string()),
                detail: None,
                sql: None,
            },
        ],
        tables: vec![
            TableSchema {
                name: "customers".to_string(),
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
fn resolves_local_cte_definition_offset() {
    let schema = sample_schema();
    let sql = "WITH recent_orders AS (SELECT * FROM orders) SELECT * FROM recent_orders;";
    let def_pos = sql.find("recent_orders").unwrap();
    let use_pos = sql.rfind("recent_orders").unwrap() + 3;

    assert_eq!(
        resolve_definition(SqlDialect::Sqlite, sql, use_pos, Some(&schema)),
        Some(DefinitionTarget::Cte {
            name: "recent_orders".to_string(),
            byte_offset: def_pos,
        })
    );
}

#[test]
fn resolves_tables_views_aliases_and_qualified_columns() {
    let schema = sample_schema();
    let sql =
        "SELECT c.email, total_cents FROM customers AS c JOIN vip_customers v ON c.id = v.id;";

    let email_pos = sql.find("email").unwrap() + 2;
    assert_eq!(
        resolve_definition(SqlDialect::Sqlite, sql, email_pos, Some(&schema)),
        Some(DefinitionTarget::Column {
            table_name: "customers".to_string(),
            column_name: "email".to_string(),
        })
    );

    let total_pos = sql.find("total_cents").unwrap();
    assert_eq!(
        resolve_definition(SqlDialect::Sqlite, sql, total_pos, Some(&schema)),
        None
    );

    let sql_with_orders =
        "SELECT total_cents FROM orders JOIN customers c ON c.id = orders.order_id;";
    let col_pos = sql_with_orders.find("total_cents").unwrap() + 4;
    assert_eq!(
        resolve_definition(SqlDialect::Sqlite, sql_with_orders, col_pos, Some(&schema)),
        Some(DefinitionTarget::Column {
            table_name: "orders".to_string(),
            column_name: "total_cents".to_string(),
        })
    );

    let alias_pos = sql.find("c.id").unwrap();
    assert_eq!(
        resolve_definition(SqlDialect::Sqlite, sql, alias_pos, Some(&schema)),
        Some(DefinitionTarget::Table {
            table_name: "customers".to_string(),
        })
    );

    let view_pos = sql.find("vip_customers").unwrap() + 4;
    assert_eq!(
        resolve_definition(SqlDialect::Sqlite, sql, view_pos, Some(&schema)),
        Some(DefinitionTarget::Object {
            object_type: SchemaObjectType::View,
            name: "vip_customers".to_string(),
            table_name: Some("vip_customers".to_string()),
        })
    );
}

#[test]
fn resolves_postgres_cast_qualified_column_and_ignores_dollar_strings() {
    let schema = sample_schema();
    let sql = "DO $$ SELECT c.email FROM customers c; $$;\nSELECT c.email::text FROM customers c;";
    let dollar_pos = sql.find("email").unwrap() + 2;
    assert_eq!(
        resolve_definition(SqlDialect::PostgreSql, sql, dollar_pos, Some(&schema)),
        None
    );

    let cast_pos = sql.rfind("email").unwrap() + 2;
    assert_eq!(
        resolve_definition(SqlDialect::PostgreSql, sql, cast_pos, Some(&schema)),
        Some(DefinitionTarget::Column {
            table_name: "customers".to_string(),
            column_name: "email".to_string(),
        })
    );
}

#[test]
fn ignores_comments_and_string_literals() {
    let schema = sample_schema();
    let sql = "SELECT 'customers', c.email -- orders\nFROM customers c;";
    let str_pos = sql.find("'customers'").unwrap() + 3;
    let comment_pos = sql.find("orders").unwrap() + 2;

    assert_eq!(
        resolve_definition(SqlDialect::Sqlite, sql, str_pos, Some(&schema)),
        None
    );
    assert_eq!(
        resolve_definition(SqlDialect::Sqlite, sql, comment_pos, Some(&schema)),
        None
    );
}

#[test]
fn mysql_resolves_backtick_qualified_identifiers() {
    let schema = sample_schema();
    let sql = "SELECT `customers`.`email` FROM `customers`;";
    let col_pos = sql.find("email").unwrap() + 1;
    assert_eq!(
        resolve_definition(SqlDialect::MySql, sql, col_pos, Some(&schema)),
        Some(DefinitionTarget::Column {
            table_name: "customers".to_string(),
            column_name: "email".to_string(),
        })
    );
}
