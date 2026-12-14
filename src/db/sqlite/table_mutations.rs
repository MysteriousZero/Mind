use super::connection::{Database, to_sqlite_value};
use super::table_ops::build_locator_where;
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, RowLocator};
use rusqlite::ToSql;
use rusqlite::types::Value;

impl Database {
    pub fn insert_table_row(
        &self,
        table_name: &str,
        values: &[(String, CellValue)],
    ) -> DbResult<()> {
        let table_columns = self.ensure_editable_table(table_name)?;
        for (col_name, _) in values {
            if !table_columns.iter().any(|col| col.name == *col_name) {
                return Err(DbError::InvalidOperation(format!(
                    "Unknown column: {col_name}"
                )));
            }
        }

        let escaped_table = table_name.replace('"', "\"\"");

        if values.is_empty() {
            let sql = format!("INSERT INTO \"{escaped_table}\" DEFAULT VALUES");
            self.connection.execute(&sql, [])?;
            return Ok(());
        }

        let col_list: Vec<String> = values
            .iter()
            .map(|(col, _)| format!("\"{}\"", col.replace('"', "\"\"")))
            .collect();
        let placeholders: Vec<String> = (1..=values.len()).map(|idx| format!("?{idx}")).collect();
        let sql = format!(
            "INSERT INTO \"{escaped_table}\" ({}) VALUES ({})",
            col_list.join(", "),
            placeholders.join(", ")
        );

        let sql_values: Vec<Value> = values.iter().map(|(_, v)| to_sqlite_value(v)).collect();
        let param_refs: Vec<&dyn ToSql> = sql_values.iter().map(|v| v as &dyn ToSql).collect();
        self.connection.execute(&sql, param_refs.as_slice())?;
        Ok(())
    }

    pub fn delete_table_row(&self, table_name: &str, locator: &RowLocator) -> DbResult<()> {
        self.ensure_editable_table(table_name)?;

        let escaped_table = table_name.replace('"', "\"\"");
        let (where_sql, where_values) = build_locator_where(locator, 1)?;
        let delete_sql = format!("DELETE FROM \"{escaped_table}\" WHERE {where_sql}");
        let param_refs: Vec<&dyn ToSql> = where_values.iter().map(|v| v as &dyn ToSql).collect();

        self.connection
            .execute_batch("SAVEPOINT mind_row_delete;")?;
        let delete_res = self.connection.execute(&delete_sql, param_refs.as_slice());
        let affected = match delete_res {
            Ok(count) => count,
            Err(error) => {
                let _ = self
                    .connection
                    .execute_batch("ROLLBACK TO mind_row_delete; RELEASE mind_row_delete;");
                return Err(error.into());
            }
        };

        if affected != 1 {
            let _ = self
                .connection
                .execute_batch("ROLLBACK TO mind_row_delete; RELEASE mind_row_delete;");
            return Err(DbError::InvalidOperation(format!(
                "Delete matched {affected} row(s); rolled back for safety"
            )));
        }

        self.connection.execute_batch("RELEASE mind_row_delete;")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::query::{SortDirection, TableQuery};

    #[test]
    fn inserts_and_deletes_rows_safely() {
        let db = Database::open(":memory:").expect("open in-memory db");
        db.execute(
            "CREATE TABLE items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL DEFAULT 'unnamed',
                note TEXT
            );",
        )
        .expect("create table");

        db.insert_table_row(
            "items",
            &[
                ("name".to_string(), CellValue::Text("alpha".to_string())),
                ("note".to_string(), CellValue::Null),
            ],
        )
        .expect("insert explicit row");

        db.insert_table_row("items", &[])
            .expect("insert default values");

        let page = db
            .fetch_table_rows(&TableQuery {
                table_name: "items".to_string(),
                limit: 10,
                offset: 0,
                sort_column: Some("id".to_string()),
                sort_direction: Some(SortDirection::Asc),
                filter_where: None,
                search_text: None,
            })
            .expect("fetch rows");

        assert_eq!(page.total_rows, 2);
        assert_eq!(page.result.rows[0][1], CellValue::Text("alpha".to_string()));
        assert_eq!(page.result.rows[0][2], CellValue::Null);
        assert_eq!(
            page.result.rows[1][1],
            CellValue::Text("unnamed".to_string())
        );

        let loc = page.row_locators[0].clone().expect("row 0 locator");
        db.delete_table_row("items", &loc)
            .expect("delete first row");

        let err = db
            .delete_table_row("items", &loc)
            .expect_err("deleting missing row should fail");
        assert!(matches!(err, DbError::InvalidOperation(_)));
    }
}
