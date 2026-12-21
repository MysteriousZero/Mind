use super::DbSession;
use super::types::{TransactionAction, TransactionOutcome, UpdatedCellOutcome};
use super::worker_protocol::{WorkerResponse, WorkerTask};
use crate::db::backend::{
    BackupReport, CsvImportReport, CsvImportRequest, ForeignKeyCheckReport, InspectionOutcome,
    InspectionReportKind, IntegrityCheckMode, IntegrityCheckReport, MaintenanceOperation,
    MaintenanceReport, RestoreReport,
};
use crate::db::error::DbResult;
use crate::db::query::{CellValue, RowLocator, SqlStatementIssue, TablePage, TableQuery};
use std::path::PathBuf;

impl DbSession {
    pub fn fetch_table_rows<F>(&self, query: TableQuery, on_done: F)
    where
        F: FnOnce(DbResult<TablePage>) + 'static,
    {
        self.dispatch(
            true,
            |request_id| WorkerTask::FetchTableRows { request_id, query },
            move |response| {
                if let WorkerResponse::TablePage(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn update_table_cell<F>(
        &self,
        table_name: String,
        locator: RowLocator,
        column_name: String,
        new_value: CellValue,
        on_done: F,
    ) where
        F: FnOnce(DbResult<UpdatedCellOutcome>) + 'static,
    {
        self.dispatch(
            true,
            |request_id| WorkerTask::UpdateTableCell {
                request_id,
                table_name,
                locator,
                column_name,
                new_value,
            },
            move |response| {
                if let WorkerResponse::UpdatedCell(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn insert_table_row<F>(
        &self,
        table_name: String,
        values: Vec<(String, CellValue)>,
        on_done: F,
    ) where
        F: FnOnce(DbResult<()>) + 'static,
    {
        self.dispatch(
            true,
            |request_id| WorkerTask::InsertTableRow {
                request_id,
                table_name,
                values,
            },
            move |response| {
                if let WorkerResponse::InsertedRow(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn delete_table_row<F>(&self, table_name: String, locator: RowLocator, on_done: F)
    where
        F: FnOnce(DbResult<()>) + 'static,
    {
        self.dispatch(
            true,
            |request_id| WorkerTask::DeleteTableRow {
                request_id,
                table_name,
                locator,
            },
            move |response| {
                if let WorkerResponse::DeletedRow(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn run_transaction<F>(&self, action: TransactionAction, on_done: F)
    where
        F: FnOnce(DbResult<TransactionOutcome>) + 'static,
    {
        self.dispatch(
            true,
            |request_id| WorkerTask::RunTransaction { request_id, action },
            move |response| {
                if let WorkerResponse::Transaction(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn run_integrity_check<F>(&self, mode: IntegrityCheckMode, on_done: F)
    where
        F: FnOnce(DbResult<IntegrityCheckReport>) + 'static,
    {
        self.dispatch(
            false,
            |request_id| WorkerTask::RunIntegrityCheck { request_id, mode },
            move |response| {
                if let WorkerResponse::IntegrityCheck(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn run_foreign_key_check<F>(&self, on_done: F)
    where
        F: FnOnce(DbResult<ForeignKeyCheckReport>) + 'static,
    {
        self.dispatch(
            false,
            |request_id| WorkerTask::RunForeignKeyCheck { request_id },
            move |response| {
                if let WorkerResponse::ForeignKeyCheck(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn backup_database<F>(&self, destination: PathBuf, on_done: F)
    where
        F: FnOnce(DbResult<BackupReport>) + 'static,
    {
        self.dispatch(
            false,
            |request_id| WorkerTask::BackupDatabase {
                request_id,
                destination,
            },
            move |response| {
                if let WorkerResponse::Backup(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn restore_database<F>(&self, source: PathBuf, on_done: F)
    where
        F: FnOnce(DbResult<RestoreReport>) + 'static,
    {
        self.dispatch(
            false,
            |request_id| WorkerTask::RestoreDatabase { request_id, source },
            move |response| {
                if let WorkerResponse::Restore(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn import_csv<F>(&self, request: CsvImportRequest, on_done: F)
    where
        F: FnOnce(DbResult<CsvImportReport>) + 'static,
    {
        self.dispatch(
            false,
            |request_id| WorkerTask::ImportCsv {
                request_id,
                request,
            },
            move |response| {
                if let WorkerResponse::CsvImport(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn validate_statements<F>(&self, statements: Vec<(usize, String)>, on_done: F)
    where
        F: FnOnce(Vec<SqlStatementIssue>) + 'static,
    {
        self.dispatch(
            false,
            |request_id| WorkerTask::ValidateStatements {
                request_id,
                statements,
            },
            move |response| {
                if let WorkerResponse::ValidatedStatements(issues) = response {
                    on_done(issues);
                }
            },
        );
    }

    pub fn run_maintenance<F>(&self, op: MaintenanceOperation, on_done: F)
    where
        F: FnOnce(DbResult<MaintenanceReport>) + 'static,
    {
        self.dispatch(
            false,
            |request_id| WorkerTask::RunMaintenance { request_id, op },
            move |response| {
                if let WorkerResponse::Maintenance(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn inspect_stats<F>(&self, kind: InspectionReportKind, on_done: F)
    where
        F: FnOnce(DbResult<InspectionOutcome>) + 'static,
    {
        self.dispatch(
            false,
            |request_id| WorkerTask::InspectStats { request_id, kind },
            move |response| {
                if let WorkerResponse::Inspection(result) = response {
                    on_done(result);
                }
            },
        );
    }
}
