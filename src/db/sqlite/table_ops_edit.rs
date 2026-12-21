use super::helpers::build_locator_where;
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator};
use crate::db::sqlite::connection::{Database, collect_statement_result, to_sqlite_value};
use rusqlite::OptionalExtension;
use rusqlite::types::{ToSql, Value};

impl Database {
    pub(in crate::db::sqlite) fn ensure_editable_table(
        &self,
        table_name: &str,
    ) -> DbResult<Vec<ColumnMetadata>> {
        let object_type: Option<String> = self
            .connection
            .query_row(
                "SELECT type FROM sqlite_schema WHERE name = ?1",
                [table_name],
                |row| row.get(0),
            )
            .optional()?;
        if object_type.as_deref() != Some("table") {
            return Err(DbError::InvalidOperation(
                "Only tables can be edited".to_string(),
            ));
        }

        self.get_table_columns(table_name)
    }

    pub fn update_table_cell(
        &self,
        table_name: &str,
        locator: &RowLocator,
        column_name: &str,
        new_value: &CellValue,
    ) -> DbResult<(Vec<CellValue>, RowLocator)> {
        let table_columns = self.ensure_editable_table(table_name)?;
        if !table_columns.iter().any(|col| col.name == column_name) {
            return Err(DbError::InvalidOperation(format!(
                "Unknown column: {column_name}"
            )));
        }

        let escaped_table = table_name.replace('"', "\"\"");
        let escaped_col = column_name.replace('"', "\"\"");

        if let RowLocator::PrimaryKey(pairs) = locator
            && new_value == &CellValue::Null
            && pairs.iter().any(|(col, _)| col == column_name)
        {
            return Err(DbError::InvalidOperation(
                "Primary key column cannot be set to NULL".to_string(),
            ));
        }

        let (where_sql, where_values) = build_locator_where(locator, 2)?;
        let update_sql =
            format!("UPDATE \"{escaped_table}\" SET \"{escaped_col}\" = ?1 WHERE {where_sql}");

        let new_sql_value = to_sqlite_value(new_value);
        let mut param_values: Vec<Value> = Vec::with_capacity(1 + where_values.len());
        param_values.push(new_sql_value);
        param_values.extend(where_values);
        let param_refs: Vec<&dyn ToSql> = param_values.iter().map(|v| v as &dyn ToSql).collect();

        self.connection.execute_batch("SAVEPOINT mind_cell_edit;")?;
        let update_res = self.connection.execute(&update_sql, param_refs.as_slice());
        let affected = match update_res {
            Ok(count) => count,
            Err(error) => {
                let _ = self
                    .connection
                    .execute_batch("ROLLBACK TO mind_cell_edit; RELEASE mind_cell_edit;");
                return Err(error.into());
            }
        };

        if affected != 1 {
            let _ = self
                .connection
                .execute_batch("ROLLBACK TO mind_cell_edit; RELEASE mind_cell_edit;");
            return Err(DbError::InvalidOperation(format!(
                "Update matched {affected} row(s); rolled back for safety"
            )));
        }

        self.connection.execute_batch("RELEASE mind_cell_edit;")?;

        let new_locator = match locator {
            RowLocator::PrimaryKey(pairs) => {
                let updated_pairs = pairs
                    .iter()
                    .map(|(col, val)| {
                        if col == column_name {
                            (col.clone(), new_value.clone())
                        } else {
                            (col.clone(), val.clone())
                        }
                    })
                    .collect();
                RowLocator::PrimaryKey(updated_pairs)
            }
            RowLocator::RowId(id) => RowLocator::RowId(*id),
        };

        let (reselect_where, reselect_values) = build_locator_where(&new_locator, 1)?;
        let reselect_refs: Vec<&dyn ToSql> =
            reselect_values.iter().map(|v| v as &dyn ToSql).collect();
        let reselect_sql = format!("SELECT * FROM \"{escaped_table}\" WHERE {reselect_where}");

        let mut stmt = self.connection.prepare(&reselect_sql)?;
        let refreshed = collect_statement_result(&mut stmt, reselect_refs.as_slice())?;
        let row_values = refreshed.rows.into_iter().next().ok_or_else(|| {
            DbError::InvalidOperation("Updated row could not be reloaded".to_string())
        })?;

        Ok((row_values, new_locator))
    }
}
