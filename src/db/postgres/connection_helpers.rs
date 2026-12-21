use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use crate::db::postgres::tls::PgSslMode;
use crate::db::query::ExplainPlanRow;
use postgres::Config;
use postgres::error::{ErrorPosition, SqlState};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn error_position_to_byte_offset(
    sql: &str,
    position: Option<&ErrorPosition>,
) -> Option<usize> {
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

pub(super) fn format_pg_validation_message(message: &str, hint: Option<&str>) -> String {
    match hint.map(str::trim).filter(|h| !h.is_empty()) {
        Some(h) => format!("{message} ({h})"),
        None => message.to_string(),
    }
}

pub(in crate::db::postgres) fn map_pg_error(sql: &str, err: postgres::Error) -> DbError {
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

pub(in crate::db::postgres) fn build_postgres_config(
    config: &ConnectionConfig,
) -> DbResult<Config> {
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

pub(super) fn prepare_explain_sql(sql: &str) -> (String, usize) {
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

pub(in crate::db::postgres) fn parse_postgres_explain_lines(
    lines: &[String],
) -> Vec<ExplainPlanRow> {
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

pub(super) fn update_tx_state_from_sql(flag: &AtomicBool, sql: &str) {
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
