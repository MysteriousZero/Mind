use super::connection::{Database, to_sqlite_value};
use crate::db::backend::{CsvImportReport, CsvImportRequest};
use crate::db::error::{DbError, DbResult};
use rusqlite::types::Value;
use rusqlite::{OptionalExtension, ToSql};
use std::collections::HashSet;
use std::time::Instant;

fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

impl Database {
    /// Imports CSV rows into a new or existing table inside an atomic savepoint.
    pub fn import_csv(&self, request: &CsvImportRequest) -> DbResult<CsvImportReport> {
        let table_name = request.table_name.trim();
        if table_name.is_empty() {
            return Err(DbError::InvalidOperation(
                "Target table name cannot be empty.".to_string(),
            ));
        }
        if request.columns.is_empty() {
            return Err(DbError::InvalidOperation(
                "CSV import requires at least one column.".to_string(),
            ));
        }

        let mut seen_cols = HashSet::new();
        for (col_name, _) in &request.columns {
            let trimmed = col_name.trim();
            if trimmed.is_empty() {
                return Err(DbError::InvalidOperation(
                    "Column name cannot be empty.".to_string(),
                ));
            }
            if !seen_cols.insert(trimmed.to_ascii_lowercase()) {
                return Err(DbError::InvalidOperation(format!(
                    "Duplicate target column name: {trimmed}"
                )));
            }
        }

        let existing_type: Option<String> = self
            .connection
            .query_row(
                "SELECT type FROM sqlite_schema WHERE name = ?1 COLLATE NOCASE",
                [table_name],
                |row| row.get(0),
            )
            .optional()?;

        if request.create_table {
            if existing_type.is_some() {
                return Err(DbError::InvalidOperation(format!(
                    "An object named \"{table_name}\" already exists."
                )));
            }
        } else {
            if existing_type.as_deref() != Some("table") {
                return Err(DbError::InvalidOperation(format!(
                    "Target table \"{table_name}\" was not found."
                )));
            }
            let table_cols = self.get_table_columns(table_name)?;
            for (col_name, _) in &request.columns {
                if !table_cols.iter().any(|c| c.name == *col_name) {
                    return Err(DbError::InvalidOperation(format!(
                        "Column \"{col_name}\" does not exist in table \"{table_name}\"."
                    )));
                }
            }
        }

        let started = Instant::now();
        let quoted_table = quote_ident(table_name);

        self.connection.execute_batch("SAVEPOINT mind_csv_import;")?;

        let import_result = (|| -> DbResult<usize> {
            if request.create_table {
                let col_defs: Vec<String> = request
                    .columns
                    .iter()
                    .map(|(name, sql_type)| {
                        let ty = if sql_type.trim().is_empty() {
                            "TEXT"
                        } else {
                            sql_type.trim()
                        };
                        format!("{} {ty}", quote_ident(name))
                    })
                    .collect();
                let create_sql = format!("CREATE TABLE {quoted_table} ({});", col_defs.join(", "));
                self.connection.execute(&create_sql, [])?;
            }

            let col_list: Vec<String> = request
                .columns
                .iter()
                .map(|(name, _)| quote_ident(name))
                .collect();
            let placeholders: Vec<String> =
                (1..=request.columns.len()).map(|i| format!("?{i}")).collect();
            let insert_sql = format!(
                "INSERT INTO {quoted_table} ({}) VALUES ({})",
                col_list.join(", "),
                placeholders.join(", ")
            );

            let mut stmt = self.connection.prepare(&insert_sql)?;
            for (row_idx, row_values) in request.rows.iter().enumerate() {
                if row_values.len() != request.columns.len() {
                    return Err(DbError::InvalidOperation(format!(
                        "Row {} has {} values, expected {}.",
                        row_idx + 1,
                        row_values.len(),
                        request.columns.len()
                    )));
                }
                let sqlite_vals: Vec<Value> =
                    row_values.iter().map(to_sqlite_value).collect();
                let params: Vec<&dyn ToSql> =
                    sqlite_vals.iter().map(|v| v as &dyn ToSql).collect();
                if let Err(err) = stmt.execute(params.as_slice()) {
                    return Err(DbError::InvalidOperation(format!(
                        "Row {} failed to insert: {err}",
                        row_idx + 1
                    )));
                }
            }

            Ok(request.rows.len())
        })();

        match import_result {
            Ok(rows_imported) => {
                self.connection
                    .execute_batch("RELEASE SAVEPOINT mind_csv_import;")?;
                let schema = self.load_schema_snapshot();
                Ok(CsvImportReport {
                    table_name: table_name.to_string(),
                    rows_imported,
                    created_table: request.create_table,
                    schema,
                    duration_ms: started.elapsed().as_millis() as u64,
                })
            }
            Err(error) => {
                let _ = self.connection.execute_batch(
                    "ROLLBACK TO SAVEPOINT mind_csv_import; RELEASE SAVEPOINT mind_csv_import;",
                );
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::query::CellValue;
    use rusqlite::Connection;

    #[test]
    fn imports_into_new_and_existing_tables_and_rolls_back_on_error() {
        let conn = Connection::open_in_memory().expect("in-memory db");
        let db = Database { connection: conn };

        let create_req = CsvImportRequest {
            table_name: "products".to_string(),
            create_table: true,
            columns: vec![
                ("id".to_string(), "INTEGER".to_string()),
                ("name".to_string(), "TEXT".to_string()),
                ("price".to_string(), "REAL".to_string()),
            ],
            rows: vec![
                vec![
                    CellValue::Integer(1),
                    CellValue::Text("Widget".into()),
                    CellValue::Float(9.5),
                ],
                vec![
                    CellValue::Integer(2),
                    CellValue::Text("Gadget".into()),
                    CellValue::Null,
                ],
            ],
        };

        let report = db.import_csv(&create_req).expect("create + import");
        assert!(report.created_table);
        assert_eq!(report.rows_imported, 2);
        let schema = report.schema.expect("schema snapshot");
        assert!(schema.tables.iter().any(|t| t.name == "products"));

        // Make `id` unique and test atomic rollback when a later row violates a constraint.
        db.execute("CREATE UNIQUE INDEX idx_products_id ON products(id);")
            .expect("create unique index");

        let failing_append = CsvImportRequest {
            table_name: "products".to_string(),
            create_table: false,
            columns: vec![
                ("id".to_string(), "INTEGER".to_string()),
                ("name".to_string(), "TEXT".to_string()),
            ],
            rows: vec![
                vec![CellValue::Integer(3), CellValue::Text("Valid".into())],
                vec![CellValue::Integer(1), CellValue::Text("Duplicate".into())],
            ],
        };

        let err = db
            .import_csv(&failing_append)
            .expect_err("duplicate id should roll back entire import");
        assert!(err.to_string().contains("Row 2"));

        let count_res = db
            .execute("SELECT COUNT(*) FROM products;")
            .expect("count products");
        assert_eq!(count_res.rows[0][0], CellValue::Integer(2));
    }
}
