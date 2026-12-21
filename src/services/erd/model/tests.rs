use super::*;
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
