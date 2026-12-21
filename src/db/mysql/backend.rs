use super::connection::MySqlDatabase;
use crate::db::backend::{
    BackendCapabilities, BackupReport, CancelToken, ConnectionConfig, CsvImportReport,
    CsvImportRequest, DatabaseBackend, InspectionOutcome, InspectionReportKind, IntegrityCheckMode,
    IntegrityCheckReport, MaintenanceOperation, MaintenanceReport, RestoreReport,
};
use crate::db::error::DbResult;
use crate::db::query::{
    CellValue, ExplainPlanRow, QueryResult, RowLocator, SqlStatementIssue, TablePage, TableQuery,
};
use crate::db::schema::SchemaSnapshot;
use mysql::prelude::Queryable;
use mysql::{Conn, OptsBuilder};
use std::path::Path;

struct MySqlCancelHandle {
    opts: OptsBuilder,
    connection_id: u32,
}

impl CancelToken for MySqlCancelHandle {
    fn cancel(&self) {
        if let Ok(mut conn) = Conn::new(self.opts.clone()) {
            let _ = conn.query_drop(format!("KILL QUERY {}", self.connection_id));
        }
    }
}

/// MySQL implementation of `DatabaseBackend` backed by `mysql::Conn`.
pub struct MySqlBackend {
    db: MySqlDatabase,
}

impl MySqlBackend {
    pub fn connect(config: &ConnectionConfig) -> DbResult<Box<dyn DatabaseBackend>> {
        let db = MySqlDatabase::open_config(config)?;
        Ok(Box::new(Self { db }))
    }
}

impl DatabaseBackend for MySqlBackend {
    fn driver_id(&self) -> &'static str {
        "mysql"
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            transactions: true,
            explain_plan: true,
            integrity_check: true,
            foreign_key_check: false,
            backup_restore: true,
            csv_import: true,
            query_cancellation: true,
            maintenance: true,
            materialized_views: false,
            relation_sizes: true,
            activity_monitoring: true,
        }
    }

    fn cancel_token(&self) -> Box<dyn CancelToken> {
        Box::new(MySqlCancelHandle {
            opts: self.db.cancel_opts.clone(),
            connection_id: self.db.connection_id,
        })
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

    fn insert_table_row(&self, table_name: &str, values: &[(String, CellValue)]) -> DbResult<()> {
        self.db.insert_table_row(table_name, values)
    }

    fn delete_table_row(&self, table_name: &str, locator: &RowLocator) -> DbResult<()> {
        self.db.delete_table_row(table_name, locator)
    }

    fn import_csv(&self, request: &CsvImportRequest) -> DbResult<CsvImportReport> {
        self.db.import_csv(request)
    }

    fn run_integrity_check(&self, mode: IntegrityCheckMode) -> DbResult<IntegrityCheckReport> {
        self.db.run_integrity_check(mode)
    }

    fn run_maintenance(&self, op: &MaintenanceOperation) -> DbResult<MaintenanceReport> {
        self.db.run_maintenance(op)
    }

    fn inspect_stats(&self, kind: InspectionReportKind) -> DbResult<InspectionOutcome> {
        self.db.inspect_stats(kind)
    }

    fn backup_to(&self, dest_path: &Path) -> DbResult<BackupReport> {
        self.db.backup_to(dest_path)
    }

    fn restore_from(&mut self, source_path: &Path) -> DbResult<RestoreReport> {
        self.db.restore_from(source_path)
    }
}
