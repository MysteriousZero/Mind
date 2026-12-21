use super::connection::MongoDatabase;
use crate::db::backend::{
    BackendCapabilities, CancelToken, ConnectionConfig, CsvImportReport, CsvImportRequest,
    DatabaseBackend, InspectionOutcome, InspectionReportKind, MaintenanceOperation,
    MaintenanceReport,
};
use crate::db::error::DbResult;
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult, RowLocator, TablePage, TableQuery};
use crate::db::schema::SchemaSnapshot;

struct NoopCancel;

impl CancelToken for NoopCancel {
    fn cancel(&self) {}
}

/// MongoDB implementation of `DatabaseBackend` backed by `mongodb::Client`.
pub struct MongoBackend {
    db: MongoDatabase,
}

impl MongoBackend {
    pub fn connect(config: &ConnectionConfig) -> DbResult<Box<dyn DatabaseBackend>> {
        let db = MongoDatabase::open_config(config)?;
        Ok(Box::new(Self { db }))
    }
}

impl DatabaseBackend for MongoBackend {
    fn driver_id(&self) -> &'static str {
        "mongodb"
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            transactions: false,
            explain_plan: true,
            integrity_check: false,
            foreign_key_check: false,
            backup_restore: false,
            csv_import: true,
            query_cancellation: false,
            maintenance: true,
            materialized_views: false,
            relation_sizes: true,
            activity_monitoring: true,
        }
    }

    fn cancel_token(&self) -> Box<dyn CancelToken> {
        Box::new(NoopCancel)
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

    fn explain_query_plan_with_params(
        &self,
        sql: &str,
        params: &[CellValue],
    ) -> DbResult<Vec<ExplainPlanRow>> {
        self.db.explain_query_plan_with_params(sql, params)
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

    fn insert_table_row(&self, table_name: &str, values: &[(String, CellValue)]) -> DbResult<()> {
        self.db.insert_table_row(table_name, values)
    }

    fn delete_table_row(&self, table_name: &str, locator: &RowLocator) -> DbResult<()> {
        self.db.delete_table_row(table_name, locator)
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
