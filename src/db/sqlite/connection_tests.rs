use super::*;

#[test]
fn executes_queries_and_maps_cell_values() {
    let db = Database::open(":memory:").expect("open in-memory db");
    db.execute(
        "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL, weight REAL, data BLOB);",
    )
    .expect("create table");

    let insert = db
        .execute("INSERT INTO items (id, name, weight, data) VALUES (1, 'bolt', 2.5, X'CAFE');")
        .expect("insert row");
    assert_eq!(insert.affected_rows, Some(1));

    let result = db
        .execute("SELECT id, name, weight, data, NULL AS empty_col FROM items;")
        .expect("select row");
    assert_eq!(
        result.columns,
        vec!["id", "name", "weight", "data", "empty_col"]
    );
    assert_eq!(
        result.rows,
        vec![vec![
            CellValue::Integer(1),
            CellValue::Text("bolt".to_string()),
            CellValue::Float(2.5),
            CellValue::Bytes(vec![0xCA, 0xFE]),
            CellValue::Null,
        ]]
    );
}

#[test]
fn cancel_handle_interrupts_long_running_query() {
    use crate::db::error::DbError;
    use std::thread;
    use std::time::Duration;

    let db = Database::open(":memory:").expect("open in-memory db");
    let cancel = db.cancel_handle();

    thread::spawn(move || {
        thread::sleep(Duration::from_millis(25));
        cancel.cancel();
    });

    let result = db.execute(
        "WITH RECURSIVE cnt(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM cnt WHERE x < 100000000) SELECT COUNT(*) FROM cnt;",
    );
    assert!(matches!(result, Err(DbError::Cancelled)));
}

#[test]
fn validates_statements_with_prepare_offsets() {
    let db = Database::open(":memory:").expect("open db");
    db.execute("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT);")
        .expect("create table");

    let issues = db.validate_statements(&[
        (0, "SELECT id FROM users".to_string()),
        (22, "SELECT * FORM users".to_string()),
        (43, "SELECT id FROM missing_tbl".to_string()),
    ]);

    assert_eq!(issues.len(), 2);
    assert_eq!(issues[0].statement_offset, 22);
    assert_eq!(issues[0].token_offset, 9);
    assert!(issues[0].message.contains("syntax error"));
    assert_eq!(issues[1].statement_offset, 43);
    assert!(issues[1].message.contains("no such table"));
}

#[test]
fn execute_reports_sql_input_error_offset() {
    use crate::db::error::DbError;

    let db = Database::open(":memory:").expect("open db");
    let err = db
        .execute("SELECT * FORM missing")
        .expect_err("syntax error");
    match err {
        DbError::SqlInput { message, offset } => {
            assert!(message.contains("syntax error"));
            assert_eq!(offset, Some(9));
        }
        other => panic!("expected SqlInput error, got {other:?}"),
    }
}

#[test]
fn explain_query_plan_returns_plan_rows_and_adjusts_error_offset() {
    let db = Database::open(":memory:").expect("open db");
    db.execute("CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT);")
        .expect("create table");
    db.execute("CREATE INDEX idx_users_email ON users(email);")
        .expect("create index");

    let plan = db
        .explain_query_plan("SELECT id FROM users WHERE email = 'a@b.c'")
        .expect("explain query plan");
    assert!(!plan.is_empty());
    assert!(
        plan.iter()
            .any(|row| row.detail.contains("idx_users_email"))
    );

    let err = db
        .explain_query_plan("SELECT * FORM users")
        .expect_err("syntax error");
    assert_eq!(err.token_offset(), Some(9));
}

#[test]
fn transaction_begin_commit_rollback_updates_state() {
    let db = Database::open(":memory:").expect("open db");
    db.execute("CREATE TABLE t (n INTEGER);")
        .expect("create table");
    assert!(!db.in_transaction());

    db.begin_transaction().expect("begin tx");
    assert!(db.in_transaction());
    db.execute("INSERT INTO t VALUES (1);").expect("insert");
    db.rollback_transaction().expect("rollback tx");
    assert!(!db.in_transaction());

    let count = db.execute("SELECT COUNT(*) FROM t;").expect("count");
    assert_eq!(count.rows[0][0], CellValue::Integer(0));

    db.begin_transaction().expect("begin tx 2");
    db.execute("INSERT INTO t VALUES (2);").expect("insert 2");
    db.commit_transaction().expect("commit tx");
    assert!(!db.in_transaction());

    let count2 = db.execute("SELECT COUNT(*) FROM t;").expect("count 2");
    assert_eq!(count2.rows[0][0], CellValue::Integer(1));
}

#[test]
fn executes_and_explains_queries_with_bound_parameters() {
    let db = Database::open(":memory:").expect("open db");
    db.execute("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, score REAL);")
        .expect("create table");
    db.execute("CREATE INDEX idx_users_name ON users(name);")
        .expect("create index");

    db.execute_with_params(
        "INSERT INTO users (id, name, score) VALUES (?1, :name, ?3);",
        &[
            CellValue::Integer(1),
            CellValue::Text("Ada".into()),
            CellValue::Float(98.5),
        ],
    )
    .expect("parameterized insert");

    let selected = db
        .execute_with_params(
            "SELECT id, score FROM users WHERE name = :name;",
            &[CellValue::Text("Ada".into())],
        )
        .expect("parameterized select");
    assert_eq!(
        selected.rows,
        vec![vec![CellValue::Integer(1), CellValue::Float(98.5)]]
    );

    let plan = db
        .explain_query_plan_with_params(
            "SELECT id FROM users WHERE name = :name;",
            &[CellValue::Text("Ada".into())],
        )
        .expect("parameterized explain");
    assert!(plan.iter().any(|row| row.detail.contains("idx_users_name")));
}
