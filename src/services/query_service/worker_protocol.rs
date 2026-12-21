use super::{
    BatchQueryOutcome, ExplainOutcome, SingleQueryOutcome, StatementExecutionSummary,
    TransactionAction, TransactionOutcome, UpdatedCellOutcome,
};
use crate::db::backend::{
    BackupReport, CsvImportReport, CsvImportRequest, DatabaseBackend, ForeignKeyCheckReport,
    InspectionOutcome, InspectionReportKind, IntegrityCheckMode, IntegrityCheckReport,
    MaintenanceOperation, MaintenanceReport, RestoreReport,
};
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, RowLocator, SqlStatementIssue, TablePage, TableQuery};
use crate::db::schema::SchemaSnapshot;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub(super) enum WorkerResponse {
    Schema(DbResult<SchemaSnapshot>),
    Single(DbResult<SingleQueryOutcome>),
    Explain(DbResult<ExplainOutcome>),
    Batch(Result<BatchQueryOutcome, (usize, DbError)>),
    TablePage(DbResult<TablePage>),
    UpdatedCell(DbResult<UpdatedCellOutcome>),
    InsertedRow(DbResult<()>),
    DeletedRow(DbResult<()>),
    Transaction(DbResult<TransactionOutcome>),
    IntegrityCheck(DbResult<IntegrityCheckReport>),
    ForeignKeyCheck(DbResult<ForeignKeyCheckReport>),
    Backup(DbResult<BackupReport>),
    Restore(DbResult<RestoreReport>),
    CsvImport(DbResult<CsvImportReport>),
    ValidatedStatements(Vec<SqlStatementIssue>),
    Maintenance(DbResult<MaintenanceReport>),
    Inspection(DbResult<InspectionOutcome>),
}

pub(super) enum WorkerTask {
    LoadSchema {
        request_id: u64,
    },
    ExecuteSingle {
        request_id: u64,
        sql: String,
        params: Vec<CellValue>,
    },
    ExplainQueryPlan {
        request_id: u64,
        sql: String,
        params: Vec<CellValue>,
    },
    ExecuteBatch {
        request_id: u64,
        statements: Vec<(String, Vec<CellValue>)>,
        cancel_flag: Arc<AtomicBool>,
    },
    FetchTableRows {
        request_id: u64,
        query: TableQuery,
    },
    UpdateTableCell {
        request_id: u64,
        table_name: String,
        locator: RowLocator,
        column_name: String,
        new_value: CellValue,
    },
    InsertTableRow {
        request_id: u64,
        table_name: String,
        values: Vec<(String, CellValue)>,
    },
    DeleteTableRow {
        request_id: u64,
        table_name: String,
        locator: RowLocator,
    },
    RunTransaction {
        request_id: u64,
        action: TransactionAction,
    },
    RunIntegrityCheck {
        request_id: u64,
        mode: IntegrityCheckMode,
    },
    RunForeignKeyCheck {
        request_id: u64,
    },
    BackupDatabase {
        request_id: u64,
        destination: PathBuf,
    },
    RestoreDatabase {
        request_id: u64,
        source: PathBuf,
    },
    ImportCsv {
        request_id: u64,
        request: CsvImportRequest,
    },
    ValidateStatements {
        request_id: u64,
        statements: Vec<(usize, String)>,
    },
    RunMaintenance {
        request_id: u64,
        op: MaintenanceOperation,
    },
    InspectStats {
        request_id: u64,
        kind: InspectionReportKind,
    },
}

pub fn execute_batch_with_cancel(
    backend: &dyn DatabaseBackend,
    statements: &[(String, Vec<CellValue>)],
    cancel_flag: &AtomicBool,
) -> Result<BatchQueryOutcome, (usize, DbError)> {
    let batch_started = Instant::now();
    let mut last_result = None;
    let mut total_affected = 0usize;
    let mut summaries = Vec::with_capacity(statements.len());

    for (idx, (statement, params)) in statements.iter().enumerate() {
        if cancel_flag.load(Ordering::SeqCst) {
            return Err((idx + 1, DbError::Cancelled));
        }

        let stmt_started = Instant::now();
        match backend.execute_with_params(statement, params) {
            Ok(result) => {
                let stmt_ms = stmt_started.elapsed().as_millis() as u64;
                if let Some(affected) = result.affected_rows {
                    total_affected += affected;
                }
                summaries.push(StatementExecutionSummary {
                    index: idx + 1,
                    affected_rows: result.affected_rows,
                    row_count: result.affected_rows.is_none().then_some(result.rows.len()),
                    duration_ms: stmt_ms,
                });
                last_result = Some(result);
            }
            Err(error) => {
                return Err((idx + 1, error));
            }
        }
    }

    let Some(last_result) = last_result else {
        return Err((
            0,
            DbError::InvalidOperation("Batch must contain at least one statement.".into()),
        ));
    };
    let schema = if cancel_flag.load(Ordering::SeqCst) {
        Err(DbError::Cancelled)
    } else {
        backend.load_schema_snapshot()
    };

    Ok(BatchQueryOutcome {
        last_result,
        total_statements: statements.len(),
        total_affected,
        summaries,
        duration_ms: batch_started.elapsed().as_millis() as u64,
        schema,
    })
}

#[cfg(test)]
mod tests {
    use super::execute_batch_with_cancel;
    use crate::db::backend::ConnectionConfig;
    use crate::db::error::DbError;
    use crate::db::registry::DriverRegistry;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn empty_batch_returns_error_instead_of_panicking() {
        let backend = DriverRegistry::with_builtin_drivers()
            .connect(&ConnectionConfig::sqlite(":memory:"))
            .expect("connect in-memory sqlite");
        for cancelled in [false, true] {
            let cancel_flag = AtomicBool::new(cancelled);
            let Err((index, DbError::InvalidOperation(message))) =
                execute_batch_with_cancel(&*backend, &[], &cancel_flag)
            else {
                panic!("empty batch should be invalid even when cancelled={cancelled}");
            };
            assert_eq!(index, 0, "no statement was executed");
            assert_eq!(message, "Batch must contain at least one statement.");
        }
    }

    #[test]
    fn one_statement_returning_no_rows_is_a_valid_batch() {
        let backend = DriverRegistry::with_builtin_drivers()
            .connect(&ConnectionConfig::sqlite(":memory:"))
            .expect("connect in-memory sqlite");
        let statements = [("SELECT 1 WHERE 0".into(), Vec::new())];
        let outcome = execute_batch_with_cancel(&*backend, &statements, &AtomicBool::new(false))
            .expect("a statement with no result rows still counts");

        assert_eq!(outcome.total_statements, 1);
        assert!(outcome.last_result.rows.is_empty());
        assert_eq!(outcome.summaries.len(), 1);
        assert_eq!(outcome.summaries[0].row_count, Some(0));
    }
}
