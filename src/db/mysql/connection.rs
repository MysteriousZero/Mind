use super::backup::MySqlBackupParams;
use super::tls::{
    MySqlSslMode, MySqlTlsConfig, format_mysql_connect_error, is_tls_unsupported_error,
};
pub(super) use super::value::{
    extract_mysql_error_offset, row_i32, row_opt_string, row_string, row_to_cells, to_mysql_value,
    update_tx_state,
};
use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult, SqlStatementIssue};
use mysql::prelude::Queryable;
use mysql::{Conn, OptsBuilder, Value};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const IO_TIMEOUT: Duration = Duration::from_secs(60);

pub struct MySqlDatabase {
    pub(super) conn: Mutex<Conn>,
    pub(super) in_transaction: AtomicBool,
    pub(super) connection_id: u32,
    pub(super) cancel_opts: OptsBuilder,
    pub(super) backup_params: MySqlBackupParams,
}

impl MySqlDatabase {
    pub fn open_config(config: &ConnectionConfig) -> DbResult<Self> {
        let host = config
            .param("host")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("localhost");
        let port_str = config.param("port").map(str::trim).unwrap_or("3306");
        let port = parse_mysql_port(port_str)?;
        let user = config
            .param("user")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                DbError::InvalidOperation("MySQL connection requires a user name.".into())
            })?;
        let database = config
            .param("database")
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let tls = MySqlTlsConfig::from_config(config)?;

        let mut base_opts = OptsBuilder::new()
            .ip_or_hostname(Some(host))
            .tcp_port(port)
            .user(Some(user))
            .pass(config.param("password"))
            .db_name(database)
            .tcp_connect_timeout(Some(CONNECT_TIMEOUT))
            .read_timeout(Some(IO_TIMEOUT))
            .write_timeout(Some(IO_TIMEOUT));

        if let Some(ssl_opts) = tls.ssl_opts() {
            base_opts = base_opts.ssl_opts(Some(ssl_opts));
        }

        let (conn, effective_opts) = match Conn::new(base_opts.clone()) {
            Ok(conn) => (conn, base_opts),
            Err(err) if tls.mode == MySqlSslMode::Prefer && is_tls_unsupported_error(&err) => {
                let fallback_opts = base_opts.ssl_opts(None);
                let conn = Conn::new(fallback_opts.clone())
                    .map_err(|e| format_mysql_connect_error(MySqlSslMode::Disable, &e))?;
                (conn, fallback_opts)
            }
            Err(err) => return Err(format_mysql_connect_error(tls.mode, &err)),
        };

        let connection_id = conn.connection_id();
        let backup_params = MySqlBackupParams {
            host: host.to_string(),
            port,
            database: database.map(str::to_string),
            user: user.to_string(),
            password: config.param("password").unwrap_or("").to_string(),
            tls,
        };
        Ok(Self {
            conn: Mutex::new(conn),
            in_transaction: AtomicBool::new(false),
            connection_id,
            cancel_opts: effective_opts,
            backup_params,
        })
    }

    pub(super) fn with_savepoint_or_tx<T>(
        &self,
        savepoint: &str,
        action: impl FnOnce(&mut Conn) -> DbResult<T>,
    ) -> DbResult<T> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let already_in_tx = self.in_transaction.load(Ordering::SeqCst);
        let start_sql = if already_in_tx {
            format!("SAVEPOINT `{savepoint}`")
        } else {
            "START TRANSACTION".to_string()
        };
        conn.query_drop(&start_sql)
            .map_err(|e| map_mysql_error(&start_sql, e))?;

        match action(&mut conn) {
            Ok(value) => {
                let commit_sql = if already_in_tx {
                    format!("RELEASE SAVEPOINT `{savepoint}`")
                } else {
                    "COMMIT".to_string()
                };
                conn.query_drop(&commit_sql)
                    .map_err(|e| map_mysql_error(&commit_sql, e))?;
                Ok(value)
            }
            Err(err) => {
                if already_in_tx {
                    let rb_sql = format!("ROLLBACK TO SAVEPOINT `{savepoint}`");
                    let rel_sql = format!("RELEASE SAVEPOINT `{savepoint}`");
                    let _ = conn.query_drop(&rb_sql);
                    let _ = conn.query_drop(&rel_sql);
                } else {
                    let _ = conn.query_drop("ROLLBACK");
                }
                Err(err)
            }
        }
    }

    pub fn execute_with_params(&self, sql: &str, params: &[CellValue]) -> DbResult<QueryResult> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let result = query_with_conn(&mut conn, sql, params)?;
        update_tx_state(&self.in_transaction, sql);
        Ok(result)
    }

    pub fn explain_query_plan_with_params(
        &self,
        sql: &str,
        params: &[CellValue],
    ) -> DbResult<Vec<ExplainPlanRow>> {
        let explain_sql = format!("EXPLAIN {sql}");
        let result = self.execute_with_params(&explain_sql, params)?;
        Ok(result
            .rows
            .into_iter()
            .enumerate()
            .map(|(i, row)| ExplainPlanRow {
                id: i as i64,
                parent: 0,
                detail: row
                    .into_iter()
                    .enumerate()
                    .map(|(idx, cell)| {
                        if let Some(col) = result.columns.get(idx) {
                            format!("{col}: {}", cell.display_text())
                        } else {
                            cell.display_text()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" | "),
            })
            .collect())
    }

    pub fn validate_statements(&self, statements: &[(usize, String)]) -> Vec<SqlStatementIssue> {
        let mut issues = Vec::new();
        if statements.is_empty() {
            return issues;
        }
        let mut conn = self.conn.lock().expect("mysql connection lock");
        for (base_offset, sql) in statements {
            if sql.trim().is_empty() {
                continue;
            }
            if let Err(err) = conn.prep(sql) {
                let mapped = map_mysql_error(sql, err);
                let (message, relative_offset) = match mapped {
                    DbError::SqlInput { message, offset } => (message, offset),
                    other => (other.to_string(), None),
                };
                issues.push(SqlStatementIssue {
                    statement_offset: *base_offset,
                    token_offset: relative_offset.unwrap_or(0),
                    message,
                });
            }
        }
        issues
    }

    pub fn in_transaction(&self) -> bool {
        self.in_transaction.load(Ordering::SeqCst)
    }

    pub fn begin_transaction(&self) -> DbResult<()> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        conn.query_drop("START TRANSACTION")
            .map_err(|e| map_mysql_error("START TRANSACTION", e))?;
        self.in_transaction.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn commit_transaction(&self) -> DbResult<()> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        conn.query_drop("COMMIT")
            .map_err(|e| map_mysql_error("COMMIT", e))?;
        self.in_transaction.store(false, Ordering::SeqCst);
        Ok(())
    }

    pub fn rollback_transaction(&self) -> DbResult<()> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        conn.query_drop("ROLLBACK")
            .map_err(|e| map_mysql_error("ROLLBACK", e))?;
        self.in_transaction.store(false, Ordering::SeqCst);
        Ok(())
    }
}

pub(super) fn parse_mysql_port(raw: &str) -> DbResult<u16> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(3306);
    }
    match trimmed.parse::<u16>() {
        Ok(port) if port > 0 => Ok(port),
        _ => Err(DbError::InvalidOperation(
            "Invalid MySQL port; expected a number from 1 to 65535.".into(),
        )),
    }
}

pub(super) fn query_with_conn(
    conn: &mut Conn,
    sql: &str,
    params: &[CellValue],
) -> DbResult<QueryResult> {
    let (columns, affected, rows) = if params.is_empty() {
        let result = conn.query_iter(sql).map_err(|e| map_mysql_error(sql, e))?;
        let columns: Vec<String> = result
            .columns()
            .as_ref()
            .iter()
            .map(|c| c.name_str().into_owned())
            .collect();
        let affected = result.affected_rows() as usize;
        let rows = result
            .collect::<mysql::Result<Vec<_>>>()
            .map_err(|e| map_mysql_error(sql, e))?;
        (columns, affected, rows)
    } else {
        let values: Vec<Value> = params.iter().map(to_mysql_value).collect();
        let result = conn
            .exec_iter(sql, values)
            .map_err(|e| map_mysql_error(sql, e))?;
        let columns: Vec<String> = result
            .columns()
            .as_ref()
            .iter()
            .map(|c| c.name_str().into_owned())
            .collect();
        let affected = result.affected_rows() as usize;
        let rows = result
            .collect::<mysql::Result<Vec<_>>>()
            .map_err(|e| map_mysql_error(sql, e))?;
        (columns, affected, rows)
    };

    let cells = rows.iter().map(row_to_cells).collect();
    let affected_rows = if columns.is_empty() {
        Some(affected)
    } else {
        None
    };

    Ok(QueryResult {
        columns,
        rows: cells,
        affected_rows,
    })
}

pub(super) fn map_mysql_error(sql: &str, err: mysql::Error) -> DbError {
    let message = err.to_string();
    let offset = extract_mysql_error_offset(sql, &message);
    DbError::SqlInput { message, offset }
}

#[cfg(test)]
mod tests {
    use super::parse_mysql_port;

    #[test]
    fn validates_mysql_port_range() {
        assert_eq!(parse_mysql_port("").unwrap(), 3306);
        assert_eq!(parse_mysql_port("3307").unwrap(), 3307);
        assert!(parse_mysql_port("0").is_err());
        assert!(parse_mysql_port("65536").is_err());
        assert!(parse_mysql_port("abc").is_err());
    }
}
