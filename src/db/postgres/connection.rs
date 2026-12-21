use super::backup::PgBackupParams;
use super::tls::{PgSslMode, PostgresTlsConfig, format_tls_connect_error};
use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult, SqlStatementIssue};
use postgres::error::{ErrorPosition, SqlState};
use postgres::types::{FromSql, IsNull, ToSql, Type, to_sql_checked};
use postgres::{CancelToken, Client, Config, NoTls, Row, SimpleQueryMessage};
use std::error::Error as StdError;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct PostgresDatabase {
    pub(super) client: Mutex<Client>,
    pub(super) in_transaction: AtomicBool,
    pub(super) tls: PostgresTlsConfig,
    pub(super) backup_params: PgBackupParams,
}

#[derive(Debug)]
pub(super) struct PgBindParam<'a>(pub &'a CellValue);

impl ToSql for PgBindParam<'_> {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut postgres::types::private::BytesMut,
    ) -> Result<IsNull, Box<dyn StdError + Sync + Send>> {
        match self.0 {
            CellValue::Null => Ok(IsNull::Yes),
            CellValue::Integer(n) => match *ty {
                Type::INT2 => (*n as i16).to_sql(ty, out),
                Type::INT4 => (*n as i32).to_sql(ty, out),
                Type::INT8 => n.to_sql(ty, out),
                Type::OID => (*n as u32).to_sql(ty, out),
                Type::FLOAT4 => (*n as f32).to_sql(ty, out),
                Type::FLOAT8 => (*n as f64).to_sql(ty, out),
                _ => n.to_string().to_sql(ty, out),
            },
            CellValue::Float(f) => match *ty {
                Type::FLOAT4 => (*f as f32).to_sql(ty, out),
                Type::FLOAT8 => f.to_sql(ty, out),
                _ => f.to_string().to_sql(ty, out),
            },
            CellValue::Text(s) => match *ty {
                Type::BOOL => match s.trim().to_ascii_lowercase().as_str() {
                    "true" | "t" | "1" => true.to_sql(ty, out),
                    "false" | "f" | "0" => false.to_sql(ty, out),
                    _ => Err(format!("Invalid boolean value: '{s}'").into()),
                },
                Type::INT2 => s.trim().parse::<i16>()?.to_sql(ty, out),
                Type::INT4 => s.trim().parse::<i32>()?.to_sql(ty, out),
                Type::INT8 => s.trim().parse::<i64>()?.to_sql(ty, out),
                Type::FLOAT4 => s.trim().parse::<f32>()?.to_sql(ty, out),
                Type::FLOAT8 => s.trim().parse::<f64>()?.to_sql(ty, out),
                _ => s.to_sql(ty, out),
            },
            CellValue::Bytes(bytes) => bytes.as_slice().to_sql(ty, out),
        }
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }

    to_sql_checked!();
}

struct PgCell(CellValue);

impl<'a> FromSql<'a> for PgCell {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn StdError + Sync + Send>> {
        let val = match *ty {
            Type::BOOL => {
                let b = <bool as FromSql>::from_sql(ty, raw)?;
                CellValue::Text(if b { "true" } else { "false" }.to_string())
            }
            Type::INT2 => CellValue::Integer(<i16 as FromSql>::from_sql(ty, raw)? as i64),
            Type::INT4 => CellValue::Integer(<i32 as FromSql>::from_sql(ty, raw)? as i64),
            Type::INT8 => CellValue::Integer(<i64 as FromSql>::from_sql(ty, raw)?),
            Type::OID => CellValue::Integer(<u32 as FromSql>::from_sql(ty, raw)? as i64),
            Type::FLOAT4 => CellValue::Float(<f32 as FromSql>::from_sql(ty, raw)? as f64),
            Type::FLOAT8 => CellValue::Float(<f64 as FromSql>::from_sql(ty, raw)?),
            Type::BYTEA => CellValue::Bytes(<Vec<u8> as FromSql>::from_sql(ty, raw)?),
            Type::JSONB => {
                let json = if raw.first() == Some(&1) {
                    std::str::from_utf8(&raw[1..])?
                } else {
                    std::str::from_utf8(raw)?
                };
                CellValue::Text(json.to_string())
            }
            Type::UUID if raw.len() == 16 => CellValue::Text(format_uuid_bytes(raw)),
            _ => match std::str::from_utf8(raw) {
                Ok(text) => CellValue::Text(text.to_string()),
                Err(_) => CellValue::Bytes(raw.to_vec()),
            },
        };
        Ok(PgCell(val))
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }
}

fn format_uuid_bytes(b: &[u8]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

fn error_position_to_byte_offset(sql: &str, position: Option<&ErrorPosition>) -> Option<usize> {
    match position? {
        ErrorPosition::Original(char_pos) => {
            let idx = (*char_pos).saturating_sub(1) as usize;
            sql.char_indices()
                .nth(idx)
                .map(|(byte_idx, _)| byte_idx)
                .or(Some(sql.len()))
        }
        ErrorPosition::Internal { .. } => None,
    }
}

fn format_pg_validation_message(message: &str, hint: Option<&str>) -> String {
    match hint.map(str::trim).filter(|h| !h.is_empty()) {
        Some(h) => format!("{message} ({h})"),
        None => message.to_string(),
    }
}

pub(super) fn map_pg_error(sql: &str, err: postgres::Error) -> DbError {
    if let Some(db_err) = err.as_db_error() {
        if *db_err.code() == SqlState::QUERY_CANCELED {
            return DbError::Cancelled;
        }
        let mut msg = db_err.message().to_string();
        if let Some(detail) = db_err.detail()
            && !detail.is_empty()
        {
            msg.push_str(&format!("\nDetail: {detail}"));
        }
        if let Some(hint) = db_err.hint()
            && !hint.is_empty()
        {
            msg.push_str(&format!("\nHint: {hint}"));
        }
        let offset = error_position_to_byte_offset(sql, db_err.position());
        return DbError::SqlInput {
            message: msg,
            offset,
        };
    }

    DbError::InvalidOperation(err.to_string())
}

pub(super) fn build_postgres_config(config: &ConnectionConfig) -> DbResult<Config> {
    let mut pg = Config::new();

    if let Some(host) = config
        .param("host")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        pg.host(host);
    } else {
        pg.host("localhost");
    }

    if let Some(port_str) = config
        .param("port")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let port = port_str.parse::<u16>().map_err(|_| {
            DbError::InvalidOperation(format!("Invalid PostgreSQL port: '{port_str}'."))
        })?;
        pg.port(port);
    } else {
        pg.port(5432);
    }

    let user = config
        .param("user")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DbError::InvalidOperation("PostgreSQL connection requires a user name.".to_string())
        })?;
    pg.user(user);

    let dbname = config
        .param("database")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(user);
    pg.dbname(dbname);

    if let Some(password) = config.param("password")
        && !password.is_empty()
    {
        pg.password(password);
    }

    let ssl_mode = PgSslMode::from_config(config)?;
    pg.ssl_mode(ssl_mode.to_postgres_ssl_mode());

    Ok(pg)
}

fn cell_from_simple_text(raw: Option<&str>) -> CellValue {
    match raw {
        Some(text) => CellValue::Text(text.to_string()),
        None => CellValue::Null,
    }
}

pub(super) fn row_to_cells(row: &Row) -> DbResult<Vec<CellValue>> {
    let mut values = Vec::with_capacity(row.len());
    for i in 0..row.len() {
        let cell: Option<PgCell> = row
            .try_get(i)
            .map_err(|err| DbError::InvalidOperation(format!("Column decode error: {err}")))?;
        values.push(cell.map(|c| c.0).unwrap_or(CellValue::Null));
    }
    Ok(values)
}

fn prepare_explain_sql(sql: &str) -> (String, usize) {
    let trimmed = sql.trim_start();
    let leading_ws = sql.len() - trimmed.len();
    let has_explain = trimmed.len() >= 7
        && trimmed[..7].eq_ignore_ascii_case("EXPLAIN")
        && trimmed[7..].starts_with(|c: char| c.is_whitespace() || c == '(');

    if has_explain {
        (trimmed.to_string(), leading_ws)
    } else {
        (format!("EXPLAIN {trimmed}"), 0)
    }
}

pub(super) fn parse_postgres_explain_lines(lines: &[String]) -> Vec<ExplainPlanRow> {
    let mut rows = Vec::new();
    let mut stack: Vec<(usize, i64)> = Vec::new();
    let mut next_id = 1i64;

    for raw in lines {
        let trimmed_end = raw.trim_end();
        if trimmed_end.trim().is_empty() {
            continue;
        }
        let indent = trimmed_end.len() - trimmed_end.trim_start().len();
        let trimmed = trimmed_end.trim_start();
        let detail = trimmed
            .strip_prefix("->")
            .map(str::trim_start)
            .unwrap_or(trimmed)
            .to_string();

        // Non-plan footer lines like `Planning Time:` or `Execution Time:` attach to root.
        let is_footer = detail.starts_with("Planning Time:")
            || detail.starts_with("Execution Time:")
            || detail.starts_with("JIT:");

        let parent = if is_footer {
            0
        } else {
            while let Some(&(top_indent, _)) = stack.last() {
                if top_indent >= indent {
                    stack.pop();
                } else {
                    break;
                }
            }
            stack.last().map(|&(_, id)| id).unwrap_or(0)
        };

        let id = next_id;
        next_id += 1;
        rows.push(ExplainPlanRow { id, parent, detail });
        if !is_footer {
            stack.push((indent, id));
        }
    }

    rows
}

fn update_tx_state_from_sql(flag: &AtomicBool, sql: &str) {
    let mut words = sql.split_whitespace();
    let Some(first) = words.next() else {
        return;
    };
    let clean = first.trim_start_matches([';', '(']);
    if clean.eq_ignore_ascii_case("BEGIN")
        || (clean.eq_ignore_ascii_case("START")
            && words
                .next()
                .is_some_and(|w| w.trim_end_matches(';').eq_ignore_ascii_case("TRANSACTION")))
    {
        flag.store(true, Ordering::SeqCst);
    } else if clean.eq_ignore_ascii_case("COMMIT")
        || clean.eq_ignore_ascii_case("END")
        || (clean.eq_ignore_ascii_case("ROLLBACK")
            && !words.next().is_some_and(|w| w.eq_ignore_ascii_case("TO")))
    {
        flag.store(false, Ordering::SeqCst);
    }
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
mod tests {
    use super::*;

    #[test]
    fn parses_postgres_explain_indentation_into_plan_tree() {
        let lines = vec![
            "Sort  (cost=12.40..12.45 rows=20 width=40)".to_string(),
            "  Sort Key: orders.id".to_string(),
            "  ->  Hash Join  (cost=1.10..11.20 rows=20 width=40)".to_string(),
            "        Hash Cond: (orders.customer_id = customers.id)".to_string(),
            "        ->  Seq Scan on orders  (cost=0.00..8.00 rows=20 width=20)".to_string(),
            "        ->  Hash  (cost=1.05..1.05 rows=5 width=24)".to_string(),
            "              ->  Seq Scan on customers  (cost=0.00..1.05 rows=5 width=24)"
                .to_string(),
        ];

        let tree = parse_postgres_explain_lines(&lines);
        assert_eq!(tree.len(), 7);
        assert_eq!(tree[0].parent, 0);
        assert!(tree[0].detail.starts_with("Sort"));
        assert_eq!(tree[2].parent, tree[0].id);
        assert!(tree[2].detail.starts_with("Hash Join"));
        assert_eq!(tree[4].parent, tree[2].id);
        assert!(tree[4].detail.starts_with("Seq Scan on orders"));
        assert_eq!(tree[6].parent, tree[5].id);
    }

    #[test]
    fn builds_postgres_config_with_defaults_and_validates_port() {
        let cfg = ConnectionConfig::new("postgres")
            .with_param("host", "db.example.com")
            .with_param("user", "alice")
            .with_param("database", "app")
            .with_param("sslmode", "verify-full");
        assert!(build_postgres_config(&cfg).is_ok());

        let bad_port = ConnectionConfig::new("postgres")
            .with_param("user", "alice")
            .with_param("port", "abc");
        assert!(build_postgres_config(&bad_port).is_err());

        let bad_ssl = ConnectionConfig::new("postgres")
            .with_param("user", "alice")
            .with_param("sslmode", "bogus");
        assert!(build_postgres_config(&bad_ssl).is_err());
    }

    #[test]
    fn converts_pg_character_positions_and_hints_for_validation() {
        let sql = "SELECT 'héllo', unknown_col FROM users;";
        // 1-based char index of 'unknown_col' (let's compute accurately)
        let char_pos = sql[..sql.find("unknown_col").unwrap()].chars().count() as u32 + 1;
        let offset = error_position_to_byte_offset(sql, Some(&ErrorPosition::Original(char_pos)));
        assert_eq!(offset, sql.find("unknown_col"));

        assert_eq!(
            error_position_to_byte_offset(
                sql,
                Some(&ErrorPosition::Internal {
                    position: 1,
                    query: "SELECT 1".to_string()
                })
            ),
            None
        );

        assert_eq!(
            format_pg_validation_message(
                "column \"emal\" does not exist",
                Some("Perhaps you meant to reference the column \"users.email\".")
            ),
            "column \"emal\" does not exist (Perhaps you meant to reference the column \"users.email\".)"
        );
    }
}
