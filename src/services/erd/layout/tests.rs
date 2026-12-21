use super::*;
use crate::services::erd::model::{ErdCardinality, ErdColumn, ErdModel, ErdRelationship, ErdTable};
use std::collections::HashMap;

fn sample_model() -> ErdModel {
    ErdModel {
        schemas: vec![],
        tables: vec![
            ErdTable {
                name: "users".to_string(),
                schema_name: None,
                columns: vec![ErdColumn {
                    name: "id".to_string(),
                    data_type: "INTEGER".to_string(),
                    is_pk: true,
                    is_fk: false,
                    not_null: true,
                    enum_type_name: None,
                }],
            },
            ErdTable {
                name: "orders".to_string(),
                schema_name: None,
                columns: vec![
                    ErdColumn {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        is_pk: true,
                        is_fk: false,
                        not_null: true,
                        enum_type_name: None,
                    },
                    ErdColumn {
                        name: "user_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        is_pk: false,
                        is_fk: true,
                        not_null: true,
                        enum_type_name: None,
                    },
                ],
            },
            ErdTable {
                name: "audit_log".to_string(),
                schema_name: None,
                columns: vec![ErdColumn {
                    name: "id".to_string(),
                    data_type: "INTEGER".to_string(),
                    is_pk: true,
                    is_fk: false,
                    not_null: true,
                    enum_type_name: None,
                }],
            },
        ],
        enums: vec![],
        relationships: vec![ErdRelationship {
            id: 1,
            from_table: "orders".to_string(),
            from_columns: vec!["user_id".to_string()],
            to_table: "users".to_string(),
            to_columns: vec!["id".to_string()],
            on_delete: "CASCADE".to_string(),
            on_update: "NO ACTION".to_string(),
            is_self_referential: false,
            cardinality: ErdCardinality::ManyToOne,
        }],
        enum_usages: vec![],
    }
}

#[test]
fn lays_out_parent_before_child_without_node_overlap() {
    let model = sample_model();
    let layout = compute_layout(&model);

    let users = &layout.nodes["users"];
    let orders = &layout.nodes["orders"];
    assert!(users.x < orders.x);

    let all: Vec<_> = layout.nodes.values().collect();
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            let a = all[i];
            let b = all[j];
            let overlaps = a.x < b.x + b.width
                && a.x + a.width > b.x
                && a.y < b.y + b.height
                && a.y + a.height > b.y;
            assert!(!overlaps, "{} overlaps {}", a.table_name, b.table_name);
        }
    }
}

#[test]
fn preserves_dragged_positions_when_merging_schema_updates() {
    let mut model = sample_model();
    let mut saved = HashMap::new();
    saved.insert("users".to_string(), (500.0, 220.0));
    model.tables.push(ErdTable {
        name: "payments".to_string(),
        schema_name: None,
        columns: vec![],
    });

    let merged = merge_with_saved_positions(&model, &saved);
    assert_eq!(merged.nodes["users"].x, 500.0);
    assert_eq!(merged.nodes["users"].y, 220.0);
    assert!(merged.nodes.contains_key("payments"));
}
