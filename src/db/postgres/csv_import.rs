use super::connection::{PgBindParam, PostgresDatabase, map_pg_error};
use super::schema_reader::{quote_pg_ident, quote_pg_qualified};
use crate::db::backend::{CsvImportReport, CsvImportRequest};
use crate::db::error::{DbError, DbResult};
use postgres::types::ToSql;
use std::collections::HashSet;
use std::time::Instant;

fn pg_column_type(sql_type: &str) -> &'static str {
    let upper = sql_type.trim().to_ascii_uppercase();
    if upper.contains("INT") {
        "BIGINT"
    } else if upper.contains("REAL") || upper.contains("FLOA") || upper.contains("DOUB") {
        "DOUBLE PRECISION"
    } else if upper.contains("BOOL") {
        "BOOLEAN"
    } else if upper.contains("BLOB") || upper.contains("BYTEA") {
        "BYTEA"
    } else {
        "TEXT"
    }
}

impl PostgresDatabase {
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

        let mut seen = HashSet::new();
        for (col_name, _) in &request.columns {
            let trimmed = col_name.trim();
            if trimmed.is_empty() {
                return Err(DbError::InvalidOperation(
                    "Column name cannot be empty.".to_string(),
                ));
            }
            if !seen.insert(trimmed.to_ascii_lowercase()) {
                return Err(DbError::InvalidOperation(format!(
                    "Duplicate target column name: {trimmed}"
                )));
            }
        }

        if !request.create_table {
            let (is_table, table_cols) = self.read_relation_info(table_name)?;
            if !is_table {
                return Err(DbError::InvalidOperation(format!(
                    "Target table \"{table_name}\" was not found."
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
        let qualified = quote_pg_qualified(table_name);

        let rows_imported = self.with_savepoint_or_tx("mind_csv_import", |client| {
            if request.create_table {
                let col_defs: Vec<String> = request
                    .columns
                    .iter()
                    .map(|(name, ty)| format!("{} {}", quote_pg_ident(name), pg_column_type(ty)))
                    .collect();
                let create_sql = format!("CREATE TABLE {qualified} ({});", col_defs.join(", "));
                client
                    .execute(&create_sql, &[])
                    .map_err(|err| map_pg_error(&create_sql, err))?;
            }

            let col_list: Vec<String> = request
                .columns
                .iter()
                .map(|(name, _)| quote_pg_ident(name))
                .collect();
            let placeholders: Vec<String> =
                (1..=request.columns.len()).map(|i| format!("${i}")).collect();
            let insert_sql = format!(
                "INSERT INTO {qualified} ({}) VALUES ({})",
                col_list.join(", "),
                placeholders.join(", ")
            );
            let stmt = client
                .prepare(&insert_sql)
                .map_err(|err| map_pg_error(&insert_sql, err))?;

            for (row_idx, row_values) in request.rows.iter().enumerate() {
                if row_values.len() != request.columns.len() {
                    return Err(DbError::InvalidOperation(format!(
                        "Row {} has {} values, expected {}.",
                        row_idx + 1,
                        row_values.len(),
                        request.columns.len()
                    )));
                }
                let pg_params: Vec<PgBindParam<'_>> =
                    row_values.iter().map(PgBindParam).collect();
                let param_refs: Vec<&(dyn ToSql + Sync)> = pg_params
                    .iter()
                    .map(|p| p as &(dyn ToSql + Sync))
                    .collect();
                if let Err(err) = client.execute(&stmt, param_refs.as_slice()) {
                    return Err(DbError::InvalidOperation(format!(
                        "Row {} failed to insert: {}",
                        row_idx + 1,
                        map_pg_error(&insert_sql, err)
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
