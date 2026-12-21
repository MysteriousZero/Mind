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
#[path = "connection_tests.rs"]
mod tests;
