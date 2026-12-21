use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator};
use crate::db::sqlite::connection::to_sqlite_value;
use rusqlite::types::Value;

pub(super) fn strip_leading_where(input: &str) -> &str {
    let trimmed = input.trim();
    if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("WHERE") {
        let rest = &trimmed[5..];
        if rest.is_empty() || rest.starts_with(char::is_whitespace) {
            return rest.trim_start();
        }
    }
    trimmed
}

pub(super) fn build_row_locator(
    pk_columns: &[&ColumnMetadata],
    columns: &[String],
    row_values: &[CellValue],
    rowid: Option<i64>,
) -> Option<RowLocator> {
    if !pk_columns.is_empty() {
        let mut pairs = Vec::with_capacity(pk_columns.len());
        let mut all_present = true;
        for pk in pk_columns {
            if let Some(idx) = columns.iter().position(|c| c == &pk.name)
                && let Some(val) = row_values.get(idx)
                && *val != CellValue::Null
            {
                pairs.push((pk.name.clone(), val.clone()));
            } else {
                all_present = false;
                break;
            }
        }
        if all_present {
            return Some(RowLocator::PrimaryKey(pairs));
        }
    }

    rowid.map(RowLocator::RowId)
}

pub(in crate::db::sqlite) fn build_locator_where(
    locator: &RowLocator,
    start_param: usize,
) -> DbResult<(String, Vec<Value>)> {
    match locator {
        RowLocator::PrimaryKey(pairs) => {
            if pairs.is_empty() {
                return Err(DbError::InvalidOperation(
                    "Empty primary key locator".to_string(),
                ));
            }
            let mut clauses = Vec::with_capacity(pairs.len());
            let mut values = Vec::with_capacity(pairs.len());
            for (idx, (col, val)) in pairs.iter().enumerate() {
                if *val == CellValue::Null {
                    return Err(DbError::InvalidOperation(
                        "Cannot locate row with NULL primary key value".to_string(),
                    ));
                }
                let escaped_col = col.replace('"', "\"\"");
                clauses.push(format!("\"{escaped_col}\" = ?{}", start_param + idx));
                values.push(to_sqlite_value(val));
            }
            Ok((clauses.join(" AND "), values))
        }
        RowLocator::RowId(id) => Ok((
            format!("_rowid_ = ?{start_param}"),
            vec![Value::Integer(*id)],
        )),
    }
}
