use super::connection::{MySqlDatabase, map_mysql_error, to_mysql_value};
use super::schema_reader::{quote_mysql_ident, quote_mysql_qualified};
use super::table_ops::read_relation_info;
use crate::db::backend::{CsvImportReport, CsvImportRequest};
use crate::db::error::{DbError, DbResult};
use mysql::Value;
use mysql::prelude::Queryable;
use std::collections::HashSet;
use std::time::Instant;

pub(super) fn mysql_column_type(sql_type: &str) -> &'static str {
    let upper = sql_type.trim().to_ascii_uppercase();
    if upper.contains("INT") {
        "BIGINT"
    } else if upper.contains("REAL") || upper.contains("FLOA") || upper.contains("DOUB") {
        "DOUBLE"
    } else if upper.contains("BOOL") {
        "BOOLEAN"
    } else if upper.contains("BLOB") || upper.contains("BYTEA") || upper.contains("BINARY") {
        "LONGBLOB"
    } else {
        "TEXT"
    }
}

impl MySqlDatabase {
    pub fn import_csv(&self, request: &CsvImportRequest) -> DbResult<CsvImportReport> {
        let table_name = request.table_name.trim();
        if table_name.is_empty() {
            return Err(DbError::InvalidOperation(
                "Target table name cannot be empty.".into(),
            ));
        }
        if request.columns.is_empty() {
            return Err(DbError::InvalidOperation(
                "CSV import requires at least one column.".into(),
            ));
        }

        let mut seen = HashSet::new();
        for (col_name, _) in &request.columns {
            let trimmed = col_name.trim();
            if trimmed.is_empty() {
                return Err(DbError::InvalidOperation(
                    "Column name cannot be empty.".into(),
                ));
            }
            if !seen.insert(trimmed.to_ascii_lowercase()) {
                return Err(DbError::InvalidOperation(format!(
                    "Duplicate target column name: {trimmed}"
                )));
            }
        }

        if !request.create_table {
            let mut conn = self.conn.lock().expect("mysql connection lock");
            let (is_table, table_cols) = read_relation_info(&mut conn, table_name)?;
            if !is_table {
                return Err(DbError::InvalidOperation(format!(
                    "Target table \"{table_name}\" was not found or is a view."
                )));
            }
            for (col_name, _) in &request.columns {
                if !table_cols.iter().any(|c| c.name == *col_name) {
                    return Err(DbError::InvalidOperation(format!(
                        "Column \"{col_name}\" does not exist in table \"{table_name}\"."
                    )));
                }
            }
        }

        let started = Instant::now();
        let qualified = quote_mysql_qualified(table_name);

        if request.create_table {
            let mut conn = self.conn.lock().expect("mysql connection lock");
            let col_defs: Vec<String> = request
                .columns
                .iter()
                .map(|(name, ty)| format!("{} {}", quote_mysql_ident(name), mysql_column_type(ty)))
                .collect();
            let create_sql = format!("CREATE TABLE {qualified} ({})", col_defs.join(", "));
            conn.query_drop(&create_sql)
                .map_err(|err| map_mysql_error(&create_sql, err))?;
        }

        let rows_imported = self.with_savepoint_or_tx("mind_csv_import", |conn| {
            let col_list: Vec<String> = request
                .columns
                .iter()
                .map(|(name, _)| quote_mysql_ident(name))
                .collect();
            let placeholders = vec!["?"; request.columns.len()].join(", ");
            let insert_sql = format!(
                "INSERT INTO {qualified} ({}) VALUES ({placeholders})",
                col_list.join(", ")
            );
            let stmt = conn
                .prep(&insert_sql)
                .map_err(|err| map_mysql_error(&insert_sql, err))?;

            for (row_idx, row_values) in request.rows.iter().enumerate() {
                if row_values.len() != request.columns.len() {
                    return Err(DbError::InvalidOperation(format!(
                        "Row {} has {} values, expected {}.",
                        row_idx + 1,
                        row_values.len(),
                        request.columns.len()
                    )));
                }
                let mysql_params: Vec<Value> = row_values.iter().map(to_mysql_value).collect();
                if let Err(err) = conn.exec_drop(&stmt, mysql_params) {
                    return Err(DbError::InvalidOperation(format!(
                        "Row {} failed to insert: {}",
                        row_idx + 1,
                        map_mysql_error(&insert_sql, err)
                    )));
                }
            }

            Ok(request.rows.len())
        })?;

        let schema = self.load_schema_snapshot();
        Ok(CsvImportReport {
            table_name: table_name.to_string(),
            rows_imported,
            created_table: request.create_table,
            schema,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::mysql_column_type;

    #[test]
    fn maps_inferred_csv_types_to_mysql_column_types() {
        assert_eq!(mysql_column_type("INTEGER"), "BIGINT");
        assert_eq!(mysql_column_type("REAL"), "DOUBLE");
        assert_eq!(mysql_column_type("BOOLEAN"), "BOOLEAN");
        assert_eq!(mysql_column_type("BLOB"), "LONGBLOB");
        assert_eq!(mysql_column_type("TEXT"), "TEXT");
    }
}
