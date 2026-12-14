use super::connection::{CancelHandle, Database};
use crate::db::backend::{
    BackendCapabilities, BackupReport, CancelToken, ConnectionConfig, CsvImportReport,
    CsvImportRequest, DatabaseBackend, ForeignKeyCheckReport, InspectionOutcome,
    InspectionReportKind, IntegrityCheckMode, IntegrityCheckReport, MaintenanceOperation,
    MaintenanceReport, RestoreReport,
};
use crate::db::error::{DbError, DbResult};
use crate::db::query::{
    CellValue, ExplainPlanRow, QueryResult, RowLocator, SqlStatementIssue, TablePage, TableQuery,
};
use crate::db::schema::SchemaSnapshot;
use std::path::Path;

struct SqliteCancelToken(CancelHandle);

impl CancelToken for SqliteCancelToken {
    fn cancel(&self) {
        self.0.cancel();
    }
}

/// Adapts the existing SQLite `Database` implementation behind the `DatabaseBackend` trait.
pub struct SqliteBackend {
    db: Database,
}

impl SqliteBackend {
    pub fn open_path(path: impl AsRef<Path>) -> DbResult<Self> {
        let db = Database::open(path)?;
        Ok(Self { db })
    }

    pub fn connect(config: &ConnectionConfig) -> DbResult<Box<dyn DatabaseBackend>> {
        let path = config
            .param("path")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DbError::InvalidOperation(
                    "SQLite connection configuration requires a 'path' parameter.".to_string(),
                )
            })?;

        Ok(Box::new(Self::open_path(path)?))
    }
}

impl DatabaseBackend for SqliteBackend {
    fn driver_id(&self) -> &'static str {
        "sqlite"
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            transactions: true,
            explain_plan: true,
            integrity_check: true,
            foreign_key_check: true,
            backup_restore: true,
            csv_import: true,
            query_cancellation: true,
            maintenance: true,
            materialized_views: false,
            relation_sizes: true,
            activity_monitoring: false,
        }
    }

    fn cancel_token(&self) -> Box<dyn CancelToken> {
        Box::new(SqliteCancelToken(self.db.cancel_handle()))
    }

    fn execute_with_params(&self, sql: &str, params: &[CellValue]) -> DbResult<QueryResult> {
        self.db.execute_with_params(sql, params)
    }

    fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot> {
        self.db.load_schema_snapshot()
    }

    fn fetch_table_rows(&self, query: &TableQuery) -> DbResult<TablePage> {
        self.db.fetch_table_rows(query)
    }

    fn validate_statements(&self, statements: &[(usize, String)]) -> Vec<SqlStatementIssue> {
        self.db.validate_statements(statements)
    }

    fn explain_query_plan_with_params(
        &self,
        sql: &str,
        params: &[CellValue],
    ) -> DbResult<Vec<ExplainPlanRow>> {
        self.db.explain_query_plan_with_params(sql, params)
    }

    fn in_transaction(&self) -> bool {
        self.db.in_transaction()
    }

    fn begin_transaction(&self) -> DbResult<()> {
        self.db.begin_transaction()
    }

    fn commit_transaction(&self) -> DbResult<()> {
        self.db.commit_transaction()
    }

    fn rollback_transaction(&self) -> DbResult<()> {
        self.db.rollback_transaction()
    }

    fn update_table_cell(
        &self,
        table_name: &str,
        locator: &RowLocator,
        column_name: &str,
        new_value: &CellValue,
    ) -> DbResult<(Vec<CellValue>, RowLocator)> {
        self.db
            .update_table_cell(table_name, locator, column_name, new_value)
    }

    fn insert_table_row(
        &self,
        table_name: &str,
        values: &[(String, CellValue)],
    ) -> DbResult<()> {
        self.db.insert_table_row(table_name, values)
    }

    fn delete_table_row(&self, table_name: &str, locator: &RowLocator) -> DbResult<()> {
        self.db.delete_table_row(table_name, locator)
    }

    fn run_integrity_check(&self, mode: IntegrityCheckMode) -> DbResult<IntegrityCheckReport> {
        self.db.run_integrity_check(mode)
    }

    fn run_foreign_key_check(&self) -> DbResult<ForeignKeyCheckReport> {
        self.db.run_foreign_key_check()
    }

    fn backup_to(&self, dest_path: &Path) -> DbResult<BackupReport> {
        self.db.backup_to(dest_path)
    }

    fn restore_from(&mut self, source_path: &Path) -> DbResult<RestoreReport> {
        self.db.restore_from(source_path)
    }

    fn import_csv(&self, request: &CsvImportRequest) -> DbResult<CsvImportReport> {
        self.db.import_csv(request)
    }

    fn run_maintenance(&self, op: &MaintenanceOperation) -> DbResult<MaintenanceReport> {
        self.db.run_maintenance(op)
    }

    fn inspect_stats(&self, kind: InspectionReportKind) -> DbResult<InspectionOutcome> {
        self.db.inspect_stats(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_backend_executes_transactions_queries_and_schema_through_trait() {
        let config = ConnectionConfig::sqlite(":memory:");
        let backend = SqliteBackend::connect(&config).expect("connect sqlite");
        assert_eq!(backend.driver_id(), "sqlite");
        assert!(backend.capabilities().transactions);
        assert!(backend.capabilities().backup_restore);

        backend
            .execute_with_params("CREATE TABLE t (id INTEGER PRIMARY KEY, label TEXT);", &[])
            .expect("create table");
        backend.begin_transaction().expect("begin");
        assert!(backend.in_transaction());
        backend
            .insert_table_row(
                "t",
                &[
                    ("id".to_string(), CellValue::Integer(1)),
                    ("label".to_string(), CellValue::Text("alpha".into())),
                ],
            )
            .expect("insert row");
        backend.commit_transaction().expect("commit");
        assert!(!backend.in_transaction());

        let snapshot = backend.load_schema_snapshot().expect("schema");
        assert!(snapshot.tables.iter().any(|t| t.name == "t"));
    }
}
