use super::*;
use crate::db::schema::SchemaObjectType;
use crate::services::sql::definition::DefinitionTarget;

#[test]
fn validates_and_formats_mql_and_suggests_completions() {
    assert!(validate_mql(r#"db.users.find({"active": true})"#).is_empty());
    assert!(!validate_mql("db.users.find({").is_empty());

    let formatted = format_mql(r#"db.users.find({"a":1,"b":[1,2]})"#);
    assert!(formatted.contains('\n'));
    assert!(formatted.contains("\"a\": 1"));

    let comps = suggest_mql_completions("find", None);
    assert!(comps.iter().any(|c| c.label == "find"));
    assert!(comps.iter().any(|c| c.label == "findOne"));
}

#[test]
fn splits_mql_statements_respecting_nesting_strings_comments_and_regex() {
    let script = r#"
// first query
db.users.find({ "note": "a;b\n//c", "re": /^foo;bar\/baz/i })
  .sort({ "name": 1 })
  .limit(10);

/* block comment with ; */
db.orders.insertOne({ "items": [1, 2], "status": "ok" })
"#;
    let spans = split_mql_statement_spans(script);
    assert_eq!(spans.len(), 2);
    let first = &script[spans[0].0..spans[0].1];
    let second = &script[spans[1].0..spans[1].1];
    assert!(first.contains("db.users.find"));
    assert!(first.contains(".limit(10)"));
    assert!(second.starts_with("db.orders.insertOne"));

    let at_first = mql_statement_at_offset(script, spans[0].0 + 5).unwrap();
    assert_eq!(at_first, spans[0]);
    let at_second = mql_statement_at_offset(script, spans[1].0 + 5).unwrap();
    assert_eq!(at_second, spans[1]);
}

#[test]
fn resolves_mql_collection_and_view_definitions() {
    use crate::db::schema::{SchemaObject, TableSchema};
    let schema = SchemaSnapshot {
        tables: vec![
            TableSchema {
                name: "users".into(),
                columns: vec![],
                foreign_keys: vec![],
            },
            TableSchema {
                name: "orders.2026".into(),
                columns: vec![],
                foreign_keys: vec![],
            },
        ],
        objects: vec![SchemaObject {
            name: "active_users".into(),
            object_type: SchemaObjectType::View,
            table_name: None,
            detail: None,
            sql: None,
        }],
        ..Default::default()
    };

    let q1 = r#"db.users.find({"active": true})"#;
    assert_eq!(
        resolve_mql_definition(q1, 4, Some(&schema)),
        Some(DefinitionTarget::Table {
            table_name: "users".into()
        })
    );
    // Cursor inside find() arguments should not resolve to a SQL column/table.
    assert_eq!(resolve_mql_definition(q1, 18, Some(&schema)), None);

    let q2 = r#"db."orders.2026".countDocuments({})"#;
    assert_eq!(
        resolve_mql_definition(q2, 6, Some(&schema)),
        Some(DefinitionTarget::Table {
            table_name: "orders.2026".into()
        })
    );

    let q3 = r#"db.active_users.find({})"#;
    assert_eq!(
        resolve_mql_definition(q3, 5, Some(&schema)),
        Some(DefinitionTarget::Object {
            object_type: SchemaObjectType::View,
            table_name: None,
            name: "active_users".into()
        })
    );
}
