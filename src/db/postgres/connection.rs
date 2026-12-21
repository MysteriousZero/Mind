#[path = "connection_helpers.rs"]
mod helpers;
#[path = "connection_types.rs"]
mod types;

use super::backup::PgBackupParams;
use super::tls::{PostgresTlsConfig, format_tls_connect_error};
use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult, SqlStatementIssue};
pub(super) use helpers::{build_postgres_config, map_pg_error, parse_postgres_explain_lines};
use helpers::{
    error_position_to_byte_offset, format_pg_validation_message, prepare_explain_sql,
    update_tx_state_from_sql,
};
use postgres::error::SqlState;
use postgres::types::ToSql;
use postgres::{CancelToken, Client, NoTls, SimpleQueryMessage};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use types::cell_from_simple_text;
pub(super) use types::{PgBindParam, row_to_cells};

#[cfg(test)]
use postgres::error::ErrorPosition;

pub struct PostgresDatabase {
    pub(super) client: Mutex<Client>,
    pub(super) in_transaction: AtomicBool,
    pub(super) tls: PostgresTlsConfig,
    pub(super) backup_params: PgBackupParams,
}

impl PostgresDatabase {
    pub fn open_config(config: &ConnectionConfig) -> DbResult<Self> {
        let pg_cfg = build_postgres_config(config)?;
        let tls = PostgresTlsConfig::from_connection_config(config)?;
        let backup_params = PgBackupParams::from_config(config);
        let client = if let Some(connector) = tls.make_connector() {
            pg_cfg
                .connect(connector)
                .map_err(|err| format_tls_connect_error(tls.mode, &err))?
        } else {
            pg_cfg
                .connect(NoTls)
                .map_err(|err| format_tls_connect_error(tls.mode, &err))?
        };
        Ok(Self {
            client: Mutex::new(client),
            in_transaction: AtomicBool::new(false),
            tls,
            backup_params,
        })
    }

    pub fn cancel_token(&self) -> (CancelToken, PostgresTlsConfig) {
        let token = self
            .client
            .lock()
            .expect("postgres client lock")
            .cancel_token();
        (token, self.tls.clone())
    }

    pub fn in_transaction(&self) -> bool {
        self.in_transaction.load(Ordering::SeqCst)
    }

    pub fn begin_transaction(&self) -> DbResult<()> {
        if self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "A transaction is already active".to_string(),
            ));
        }
        let mut client = self.client.lock().expect("postgres client lock");
        client
            .batch_execute("BEGIN;")
            .map_err(|err| map_pg_error("BEGIN;", err))?;
        self.in_transaction.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn commit_transaction(&self) -> DbResult<()> {
        if !self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "No active transaction to commit".to_string(),
            ));
        }
        let mut client = self.client.lock().expect("postgres client lock");
        client
            .batch_execute("COMMIT;")
            .map_err(|err| map_pg_error("COMMIT;", err))?;
        self.in_transaction.store(false, Ordering::SeqCst);
        Ok(())
    }

    pub fn rollback_transaction(&self) -> DbResult<()> {
        if !self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "No active transaction to roll back".to_string(),
            ));
        }
        let mut client = self.client.lock().expect("postgres client lock");
        client
            .batch_execute("ROLLBACK;")
            .map_err(|err| map_pg_error("ROLLBACK;", err))?;
        self.in_transaction.store(false, Ordering::SeqCst);
        Ok(())
    }

    pub fn execute_with_params(&self, sql: &str, params: &[CellValue]) -> DbResult<QueryResult> {
        let mut client = self.client.lock().expect("postgres client lock");

        if params.is_empty() {
            let messages = client
                .simple_query(sql)
                .map_err(|err| map_pg_error(sql, err))?;

            let mut columns: Option<Vec<String>> = None;
            let mut rows = Vec::new();
            let mut last_affected = None;

            for msg in messages {
                match msg {
                    SimpleQueryMessage::Row(row) => {
                        if columns.is_none() {
                            columns =
                                Some(row.columns().iter().map(|c| c.name().to_string()).collect());
                        }
                        let mut cells = Vec::with_capacity(row.len());
                        for idx in 0..row.len() {
                            cells.push(cell_from_simple_text(row.get(idx)));
                        }
                        rows.push(cells);
                    }
                    SimpleQueryMessage::CommandComplete(count) => {
                        last_affected = Some(count as usize);
                    }
                    SimpleQueryMessage::RowDescription(desc) if columns.is_none() => {
                        columns = Some(desc.iter().map(|c| c.name().to_string()).collect());
                    }
                    _ => {}
                }
            }

            update_tx_state_from_sql(&self.in_transaction, sql);

            if let Some(cols) = columns {
                return Ok(QueryResult {
                    columns: cols,
                    rows,
                    affected_rows: None,
                });
            }

            return Ok(QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                affected_rows: Some(last_affected.unwrap_or(0)),
            });
        }

        let stmt = client.prepare(sql).map_err(|err| map_pg_error(sql, err))?;
        let pg_params: Vec<PgBindParam<'_>> = params.iter().map(PgBindParam).collect();
        let param_refs: Vec<&(dyn ToSql + Sync)> =
            pg_params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();

        let res = if stmt.columns().is_empty() {
            let affected = client
                .execute(&stmt, param_refs.as_slice())
                .map_err(|err| map_pg_error(sql, err))?;
            Ok(QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                affected_rows: Some(affected as usize),
            })
        } else {
            let cols: Vec<String> = stmt
                .columns()
                .iter()
                .map(|c| c.name().to_string())
                .collect();
            let raw_rows = client
                .query(&stmt, param_refs.as_slice())
                .map_err(|err| map_pg_error(sql, err))?;
            let mut rows = Vec::with_capacity(raw_rows.len());
            for row in &raw_rows {
                rows.push(row_to_cells(row)?);
            }
            Ok(QueryResult {
                columns: cols,
                rows,
                affected_rows: None,
            })
        };

        if res.is_ok() {
            update_tx_state_from_sql(&self.in_transaction, sql);
        }
        res
    }

    pub fn explain_query_plan_with_params(
        &self,
        sql: &str,
        params: &[CellValue],
    ) -> DbResult<Vec<ExplainPlanRow>> {
        let (explain_sql, _) = prepare_explain_sql(sql);
        let result = self.execute_with_params(&explain_sql, params)?;
        let lines: Vec<String> = result
            .rows
            .into_iter()
            .filter_map(|mut row| row.drain(..).next().map(|cell| cell.display_text()))
            .collect();
        Ok(parse_postgres_explain_lines(&lines))
    }

    pub fn validate_statements(&self, statements: &[(usize, String)]) -> Vec<SqlStatementIssue> {
        let mut issues = Vec::new();
        if statements.is_empty() {
            return issues;
        }

        let mut client = self.client.lock().expect("postgres client lock");
        let use_savepoint = self.in_transaction();

        for (base_offset, sql) in statements {
            if sql.trim().is_empty() {
                continue;
            }

            if use_savepoint
                && client
                    .batch_execute("SAVEPOINT mind_validate_stmt;")
                    .is_err()
            {
                // If the user's open transaction is already aborted (25P02), skip further
                // server validation until COMMIT/ROLLBACK instead of disturbing transaction state.
                break;
            }

            let prep = client.prepare(sql);
            if use_savepoint {
                let cleanup = if prep.is_ok() {
                    "RELEASE SAVEPOINT mind_validate_stmt;"
                } else {
                    "ROLLBACK TO SAVEPOINT mind_validate_stmt; RELEASE SAVEPOINT mind_validate_stmt;"
                };
                if client.batch_execute(cleanup).is_err() {
                    break;
                }
            }

            if let Err(err) = prep
                && let Some(db_err) = err.as_db_error()
            {
                if *db_err.code() == SqlState::FEATURE_NOT_SUPPORTED
                    && db_err
                        .message()
                        .contains("cannot insert multiple commands into a prepared statement")
                {
                    continue;
                }

                let token_offset = error_position_to_byte_offset(sql, db_err.position())
                    .unwrap_or(0)
                    .min(sql.len());
                issues.push(SqlStatementIssue {
                    statement_offset: *base_offset,
                    token_offset,
                    message: format_pg_validation_message(db_err.message(), db_err.hint()),
                });
            }
        }

        issues
    }
}

#[cfg(test)]
#[path = "connection_tests.rs"]
mod tests;
