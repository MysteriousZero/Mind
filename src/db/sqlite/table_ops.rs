#[path = "table_ops_edit.rs"]
mod edit;
#[path = "table_ops_helpers.rs"]
mod helpers;

use super::connection::{Database, collect_statement_result};
use crate::db::error::DbResult;
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, QueryResult, SortDirection, TablePage, TableQuery};
pub(super) use helpers::build_locator_where;
use helpers::{build_row_locator, strip_leading_where};
use rusqlite::OptionalExtension;
use rusqlite::types::ToSql;

impl Database {
    pub fn fetch_table_rows(&self, query: &TableQuery) -> DbResult<TablePage> {
        let escaped_name = query.table_name.replace('"', "\"\"");
        let object_type: Option<String> = self
            .connection
            .query_row(
                "SELECT type FROM sqlite_schema WHERE name = ?1",
                [&query.table_name],
                |row| row.get(0),
            )
            .optional()?;

        let is_table = object_type.as_deref() == Some("table");
        let table_columns = self.get_table_columns(&query.table_name)?;

        let mut pk_columns: Vec<&ColumnMetadata> = table_columns
            .iter()
            .filter(|col| col.primary_key_position > 0)
            .collect();
        pk_columns.sort_by_key(|col| col.primary_key_position);

        let has_rowid = if is_table {
            self.connection
                .prepare(&format!("SELECT _rowid_ FROM \"{escaped_name}\" LIMIT 0"))
                .is_ok()
        } else {
            false
        };

        let (editable, read_only_reason) = if !is_table {
            (false, Some("Views are read-only".to_string()))
        } else if pk_columns.is_empty() && !has_rowid {
            (false, Some("Table has no primary key or rowid".to_string()))
        } else {
            (true, None)
        };

        let mut where_clauses = Vec::new();
        let mut search_pattern: Option<String> = None;

        if let Some(search) = query
            .search_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !table_columns.is_empty()
        {
            let escaped_like = search
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            search_pattern = Some(format!("%{escaped_like}%"));

            let search_preds = table_columns
                .iter()
                .map(|col| {
                    let col_name = col.name.replace('"', "\"\"");
                    format!("CAST(\"{col_name}\" AS TEXT) LIKE ?1 ESCAPE '\\'")
                })
                .collect::<Vec<_>>()
                .join(" OR ");
            where_clauses.push(format!("({search_preds})"));
        }

        if let Some(filter) = query
            .filter_where
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let body = strip_leading_where(filter);
            if !body.is_empty() {
                where_clauses.push(format!("({body})"));
            }
        }

        let where_sql = if where_clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_clauses.join(" AND "))
        };

        let order_sql = match (&query.sort_column, query.sort_direction) {
            (Some(col_name), Some(dir))
                if table_columns.iter().any(|col| &col.name == col_name) =>
            {
                let escaped_col = col_name.replace('"', "\"\"");
                let dir_str = match dir {
                    SortDirection::Asc => "ASC",
                    SortDirection::Desc => "DESC",
                };
                format!(" ORDER BY \"{escaped_col}\" {dir_str}")
            }
            _ => String::new(),
        };

        let count_sql = format!("SELECT COUNT(*) FROM \"{escaped_name}\"{where_sql}");
        let total_rows: i64 = if let Some(pattern) = &search_pattern {
            self.connection
                .query_row(&count_sql, [pattern], |row| row.get(0))?
        } else {
            self.connection
                .query_row(&count_sql, [], |row| row.get(0))?
        };

        let select_cols = if has_rowid {
            "_rowid_ AS _mind_rowid, *"
        } else {
            "*"
        };

        let limit_val = query.limit as i64;
        let offset_val = query.offset as i64;
        let raw_result = if let Some(pattern) = &search_pattern {
            let data_sql = format!(
                "SELECT {select_cols} FROM \"{escaped_name}\"{where_sql}{order_sql} LIMIT ?2 OFFSET ?3"
            );
            let mut statement = self.connection.prepare(&data_sql)?;
            let params: [&dyn ToSql; 3] = [pattern, &limit_val, &offset_val];
            collect_statement_result(&mut statement, &params[..])?
        } else {
            let data_sql = format!(
                "SELECT {select_cols} FROM \"{escaped_name}\"{where_sql}{order_sql} LIMIT ?1 OFFSET ?2"
            );
            let mut statement = self.connection.prepare(&data_sql)?;
            collect_statement_result(&mut statement, [limit_val, offset_val])?
        };

        let (result, row_locators) = if has_rowid {
            let columns = raw_result.columns.into_iter().skip(1).collect::<Vec<_>>();
            let mut rows = Vec::with_capacity(raw_result.rows.len());
            let mut locators = Vec::with_capacity(raw_result.rows.len());

            for raw_row in raw_result.rows {
                let mut iter = raw_row.into_iter();
                let rowid = match iter.next() {
                    Some(CellValue::Integer(id)) => Some(id),
                    _ => None,
                };
                let row_values: Vec<CellValue> = iter.collect();
                let locator = if editable {
                    build_row_locator(&pk_columns, &columns, &row_values, rowid)
                } else {
                    None
                };
                rows.push(row_values);
                locators.push(locator);
            }

            (
                QueryResult {
                    columns,
                    rows,
                    affected_rows: None,
                },
                locators,
            )
        } else {
            let locators = raw_result
                .rows
                .iter()
                .map(|row_values| {
                    if editable {
                        build_row_locator(&pk_columns, &raw_result.columns, row_values, None)
                    } else {
                        None
                    }
                })
                .collect();
            (raw_result, locators)
        };

        Ok(TablePage {
            result,
            total_rows: total_rows.max(0) as usize,
            editable,
            columns: table_columns,
            row_locators,
            read_only_reason,
        })
    }
}

#[cfg(test)]
#[path = "table_ops_tests.rs"]
mod tests;
