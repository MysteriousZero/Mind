use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult, SqlStatementIssue};
use rusqlite::types::Value;
use rusqlite::{Connection, InterruptHandle};
use std::path::Path;

pub struct CancelHandle {
    inner: InterruptHandle,
}

impl CancelHandle {
    pub fn cancel(&self) {
        self.inner.interrupt();
    }
}

pub struct Database {
    pub(super) connection: Connection,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> DbResult<Self> {
        let connection = Connection::open(path)?;

        Ok(Self { connection })
    }

    pub fn cancel_handle(&self) -> CancelHandle {
        CancelHandle {
            inner: self.connection.get_interrupt_handle(),
        }
    }

    pub fn in_transaction(&self) -> bool {
        !self.connection.is_autocommit()
    }

    pub fn begin_transaction(&self) -> DbResult<()> {
        if self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "A transaction is already active".to_string(),
            ));
        }
        self.connection.execute_batch("BEGIN TRANSACTION;")?;
        Ok(())
    }

    pub fn commit_transaction(&self) -> DbResult<()> {
        if !self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "No active transaction to commit".to_string(),
            ));
        }
        self.connection.execute_batch("COMMIT;")?;
        Ok(())
    }

    pub fn rollback_transaction(&self) -> DbResult<()> {
        if !self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "No active transaction to roll back".to_string(),
            ));
        }
        self.connection.execute_batch("ROLLBACK;")?;
        Ok(())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn execute(&self, sql: &str) -> DbResult<QueryResult> {
        self.execute_with_params(sql, &[])
    }

    pub fn execute_with_params(&self, sql: &str, params: &[CellValue]) -> DbResult<QueryResult> {
        let mut statement = self.connection.prepare(sql)?;
        let sqlite_values: Vec<Value> = params.iter().map(to_sqlite_value).collect();
        let param_refs: Vec<&dyn rusqlite::ToSql> = sqlite_values
            .iter()
            .map(|v| v as &dyn rusqlite::ToSql)
            .collect();
        collect_statement_result(&mut statement, param_refs.as_slice())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn explain_query_plan(&self, sql: &str) -> DbResult<Vec<ExplainPlanRow>> {
        self.explain_query_plan_with_params(sql, &[])
    }

    pub fn explain_query_plan_with_params(
        &self,
        sql: &str,
        params: &[CellValue],
    ) -> DbResult<Vec<ExplainPlanRow>> {
        let (explain_sql, added_prefix, skipped_prefix) = prepare_explain_sql(sql);
        let map_err = |err: DbError| match err {
            DbError::SqlInput {
                message,
                offset: Some(off),
            } => DbError::SqlInput {
                message,
                offset: Some(
                    off.saturating_sub(added_prefix)
                        .saturating_add(skipped_prefix),
                ),
            },
            other => other,
        };

        let mut statement = self
            .connection
            .prepare(&explain_sql)
            .map_err(|e| map_err(DbError::from(e)))?;
        let sqlite_values: Vec<Value> = params.iter().map(to_sqlite_value).collect();
        let param_refs: Vec<&dyn rusqlite::ToSql> = sqlite_values
            .iter()
            .map(|v| v as &dyn rusqlite::ToSql)
            .collect();
        let mut rows_iter = statement
            .query(param_refs.as_slice())
            .map_err(|e| map_err(DbError::from(e)))?;
        let mut plan = Vec::new();
        while let Some(row) = rows_iter.next().map_err(|e| map_err(DbError::from(e)))? {
            let id: i64 = row.get(0)?;
            let parent: i64 = row.get(1)?;
            let detail: String = row.get(3)?;
            plan.push(ExplainPlanRow { id, parent, detail });
        }
        Ok(plan)
    }

    pub fn validate_statements(&self, statements: &[(usize, String)]) -> Vec<SqlStatementIssue> {
        let mut issues = Vec::new();
        for (base_offset, sql) in statements {
            match self.connection.prepare(sql) {
                Ok(_) => {}
                Err(rusqlite::Error::SqlInputError { msg, offset, .. }) => {
                    let token_offset = (offset.max(0) as usize).min(sql.len());
                    issues.push(SqlStatementIssue {
                        statement_offset: *base_offset,
                        token_offset,
                        message: msg,
                    });
                }
                Err(rusqlite::Error::SqliteFailure(_, Some(msg))) => {
                    if !msg.eq_ignore_ascii_case("not an error") {
                        issues.push(SqlStatementIssue {
                            statement_offset: *base_offset,
                            token_offset: 0,
                            message: msg,
                        });
                    }
                }
                Err(_) => {}
            }
        }
        issues
    }
}

fn skip_keyword_ci<'a>(s: &'a str, kw: &str) -> Option<&'a str> {
    if s.len() < kw.len() || !s.is_char_boundary(kw.len()) {
        return None;
    }
    let (head, tail) = s.split_at(kw.len());
    if !head.eq_ignore_ascii_case(kw) {
        return None;
    }
    let trimmed_tail = tail.trim_start();
    if trimmed_tail.len() == tail.len() {
        return None;
    }
    Some(trimmed_tail)
}

fn prepare_explain_sql(sql: &str) -> (String, usize, usize) {
    const PREFIX: &str = "EXPLAIN QUERY PLAN ";
    let trimmed = sql.trim_start();
    let leading_ws = sql.len() - trimmed.len();

    if let Some(after_explain) = skip_keyword_ci(trimmed, "EXPLAIN") {
        if let Some(after_query) = skip_keyword_ci(after_explain, "QUERY")
            && skip_keyword_ci(after_query, "PLAN").is_some()
        {
            return (trimmed.to_string(), 0, leading_ws);
        }
        let skipped = sql.len() - after_explain.len();
        return (format!("{PREFIX}{after_explain}"), PREFIX.len(), skipped);
    }

    (format!("{PREFIX}{trimmed}"), PREFIX.len(), leading_ws)
}

pub(super) fn collect_statement_result(
    statement: &mut rusqlite::Statement<'_>,
    params: impl rusqlite::Params,
) -> DbResult<QueryResult> {
    let column_count = statement.column_count();

    if column_count > 0 {
        let columns = statement
            .column_names()
            .map(|name| name.to_string())
            .collect();

        let mut rows = Vec::new();
        let mut query_rows = statement.query(params)?;

        while let Some(row) = query_rows.next()? {
            let mut values = Vec::new();

            for index in 0..column_count {
                values.push(from_sqlite_value(row.get::<usize, Value>(index)?));
            }

            rows.push(values);
        }

        Ok(QueryResult {
            columns,
            rows,
            affected_rows: None,
        })
    } else {
        let affected_rows = statement.execute(params)?;

        Ok(QueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            affected_rows: Some(affected_rows),
        })
    }
}

pub(super) fn to_sqlite_value(value: &CellValue) -> Value {
    match value {
        CellValue::Null => Value::Null,
        CellValue::Integer(n) => Value::Integer(*n),
        CellValue::Float(f) => Value::Real(*f),
        CellValue::Text(s) => Value::Text(s.clone()),
        CellValue::Bytes(bytes) => Value::Blob(bytes.clone()),
    }
}

pub(super) fn from_sqlite_value(value: Value) -> CellValue {
    match value {
        Value::Null => CellValue::Null,
        Value::Integer(value) => CellValue::Integer(value),
        Value::Real(value) => CellValue::Float(value),
        Value::Text(value) => CellValue::Text(value),
        Value::Blob(value) => CellValue::Bytes(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executes_queries_and_maps_cell_values() {
        let db = Database::open(":memory:").expect("open in-memory db");
        db.execute("CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL, weight REAL, data BLOB);")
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
}
