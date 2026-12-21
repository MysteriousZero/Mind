use crate::db::query::CellValue;
use mysql::{Row, Value};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn to_mysql_value(v: &CellValue) -> Value {
    match v {
        CellValue::Null => Value::NULL,
        CellValue::Integer(n) => Value::Int(*n),
        CellValue::Float(n) => Value::Double(*n),
        CellValue::Text(s) => Value::Bytes(s.as_bytes().to_vec()),
        CellValue::Bytes(b) => Value::Bytes(b.clone()),
    }
}

pub(super) fn from_mysql_value(v: &Value) -> CellValue {
    match v {
        Value::NULL => CellValue::Null,
        Value::Int(n) => CellValue::Integer(*n),
        Value::UInt(n) => i64::try_from(*n)
            .map(CellValue::Integer)
            .unwrap_or_else(|_| CellValue::Text(n.to_string())),
        Value::Float(n) => CellValue::Float(*n as f64),
        Value::Double(n) => CellValue::Float(*n),
        Value::Bytes(b) => match String::from_utf8(b.clone()) {
            Ok(s) => CellValue::Text(s),
            Err(_) => CellValue::Bytes(b.clone()),
        },
        Value::Date(year, month, day, hour, minute, second, micros) => {
            CellValue::Text(format_mysql_date(
                *year, *month, *day, *hour, *minute, *second, *micros,
            ))
        }
        Value::Time(is_neg, days, hours, minutes, seconds, micros) => {
            CellValue::Text(format_mysql_time(
                *is_neg, *days, *hours, *minutes, *seconds, *micros,
            ))
        }
    }
}

fn format_mysql_date(
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    micros: u32,
) -> String {
    if hour == 0 && minute == 0 && second == 0 && micros == 0 {
        format!("{year:04}-{month:02}-{day:02}")
    } else if micros == 0 {
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
    } else {
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{micros:06}")
    }
}

fn format_mysql_time(
    is_neg: bool,
    days: u32,
    hours: u8,
    minutes: u8,
    seconds: u8,
    micros: u32,
) -> String {
    let sign = if is_neg { "-" } else { "" };
    let total_hours = u64::from(days) * 24 + u64::from(hours);
    if micros == 0 {
        format!("{sign}{total_hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{sign}{total_hours:02}:{minutes:02}:{seconds:02}.{micros:06}")
    }
}

pub(super) fn row_to_cells(row: &Row) -> Vec<CellValue> {
    (0..row.len())
        .map(|i| {
            row.as_ref(i)
                .map(from_mysql_value)
                .unwrap_or(CellValue::Null)
        })
        .collect()
}

pub(super) fn row_string(row: &Row, index: usize) -> String {
    row.get::<Option<String>, _>(index)
        .flatten()
        .unwrap_or_default()
}

pub(super) fn row_opt_string(row: &Row, index: usize) -> Option<String> {
    row.get::<Option<String>, _>(index)
        .flatten()
        .filter(|s| !s.is_empty())
}

pub(super) fn row_i32(row: &Row, index: usize) -> i32 {
    row.get::<Option<i64>, _>(index)
        .flatten()
        .and_then(|v| i32::try_from(v).ok())
        .unwrap_or(0)
}

pub(super) fn update_tx_state(flag: &AtomicBool, sql: &str) {
    let Some((first, second)) = leading_sql_keywords(sql, 2) else {
        return;
    };
    match first.as_str() {
        "BEGIN" => flag.store(true, Ordering::SeqCst),
        "START" if second.as_deref() == Some("TRANSACTION") => {
            flag.store(true, Ordering::SeqCst);
        }
        "COMMIT" => flag.store(false, Ordering::SeqCst),
        "ROLLBACK" if second.as_deref() != Some("TO") => {
            flag.store(false, Ordering::SeqCst);
        }
        // MySQL implicitly commits the active transaction before DDL and maintenance statements.
        "CREATE" | "ALTER" | "DROP" | "TRUNCATE" | "RENAME" | "OPTIMIZE" | "ANALYZE" | "LOCK"
        | "UNLOCK" => {
            if flag.load(Ordering::SeqCst) {
                flag.store(false, Ordering::SeqCst);
            }
        }
        _ => {}
    }
}

pub(super) fn extract_mysql_error_offset(sql: &str, message: &str) -> Option<usize> {
    let line_marker = " at line ";
    let line_idx = message.rfind(line_marker)?;
    let line_digits: String = message[line_idx + line_marker.len()..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let target_line: usize = line_digits.parse().ok()?;
    if target_line == 0 {
        return None;
    }

    let mut line_start = 0usize;
    for _ in 1..target_line {
        let rel = sql[line_start..].find('\n')?;
        line_start += rel + 1;
    }
    let line_end = sql[line_start..]
        .find('\n')
        .map_or(sql.len(), |rel| line_start + rel);

    if let Some(near_idx) = message[..line_idx].rfind("near '") {
        let snippet_start = near_idx + "near '".len();
        if let Some(quote_end) = message[snippet_start..line_idx].rfind('\'') {
            let snippet = &message[snippet_start..snippet_start + quote_end];
            if !snippet.is_empty() {
                if let Some(rel) = sql[line_start..line_end].find(snippet) {
                    return Some(line_start + rel);
                }
                if let Some(rel) = sql[line_start..].find(snippet) {
                    return Some(line_start + rel);
                }
            }
        }
    }

    let leading_ws = sql[line_start..line_end]
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(0);
    Some((line_start + leading_ws).min(sql.len()))
}

fn leading_sql_keywords(sql: &str, count: usize) -> Option<(String, Option<String>)> {
    use crate::services::sql::dialect::SqlDialect;
    use crate::services::sql::lexer::{SqlToken, tokenize_sql};

    let mut words = Vec::with_capacity(count);
    for token in tokenize_sql(SqlDialect::MySql, sql) {
        if let SqlToken::Word { text, .. } = token {
            words.push(text.to_ascii_uppercase());
            if words.len() >= count {
                break;
            }
        } else if !matches!(token, SqlToken::Punct(_)) {
            break;
        }
    }
    let first = words.first()?.clone();
    let second = words.get(1).cloned();
    Some((first, second))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_mysql_temporal_values_as_iso_strings() {
        assert_eq!(
            from_mysql_value(&Value::Date(2026, 12, 21, 0, 0, 0, 0)),
            CellValue::Text("2026-12-21".into())
        );
        assert_eq!(
            from_mysql_value(&Value::Date(2026, 12, 21, 8, 15, 30, 0)),
            CellValue::Text("2026-12-21 08:15:30".into())
        );
        assert_eq!(
            from_mysql_value(&Value::Date(2026, 12, 21, 8, 15, 30, 123456)),
            CellValue::Text("2026-12-21 08:15:30.123456".into())
        );
        assert_eq!(
            from_mysql_value(&Value::Time(true, 1, 2, 3, 4, 0)),
            CellValue::Text("-26:03:04".into())
        );
    }

    #[test]
    fn tracks_transactions_ignoring_leading_comments_and_rollback_to() {
        let flag = AtomicBool::new(false);
        update_tx_state(&flag, "/* comment */\n# hash comment\nSTART TRANSACTION;");
        assert!(flag.load(Ordering::SeqCst));

        update_tx_state(&flag, "ROLLBACK TO SAVEPOINT sp1;");
        assert!(flag.load(Ordering::SeqCst));

        update_tx_state(&flag, "-- end tx\nCOMMIT;");
        assert!(!flag.load(Ordering::SeqCst));

        update_tx_state(&flag, "BEGIN");
        assert!(flag.load(Ordering::SeqCst));

        update_tx_state(&flag, "ALTER TABLE users ADD COLUMN age INT;");
        assert!(!flag.load(Ordering::SeqCst));
    }

    #[test]
    fn extracts_byte_offset_from_mysql_syntax_error() {
        let sql = "SELECT id\nFORM users WHERE id = 1;";
        let msg = "You have an error in your SQL syntax; check the manual that corresponds to your MySQL server version for the right syntax to use near 'users WHERE id = 1' at line 2";
        assert_eq!(extract_mysql_error_offset(sql, msg), sql.find("users"));

        let eof_msg = "You have an error in your SQL syntax; ... near '' at line 2";
        assert_eq!(extract_mysql_error_offset(sql, eof_msg), sql.find("FORM"));
    }
}
