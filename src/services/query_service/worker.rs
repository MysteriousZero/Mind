use super::{
    BatchQueryOutcome, ExplainOutcome, SingleQueryOutcome, StatementExecutionSummary,
    TransactionAction, TransactionOutcome, UpdatedCellOutcome, deliver_response,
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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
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

    let last_result = last_result.expect("batch must contain at least one statement");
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

pub(super) fn spawn_worker(
    session_id: u64,
    mut database: Box<dyn DatabaseBackend>,
    rx: mpsc::Receiver<WorkerTask>,
    worker_tx_flag: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("mind-db-worker".to_string())
        .spawn(move || {
            while let Ok(task) = rx.recv() {
                match task {
                    WorkerTask::LoadSchema { request_id } => {
                        let response = WorkerResponse::Schema(database.load_schema_snapshot());
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(session_id, request_id, response, Some(in_tx));
                    }
                    WorkerTask::ExecuteSingle {
                        request_id,
                        sql,
                        params,
                    } => {
                        let started = Instant::now();
                        let outcome = database.execute_with_params(&sql, &params).map(|result| {
                            let duration_ms = started.elapsed().as_millis() as u64;
                            SingleQueryOutcome {
                                result,
                                schema: database.load_schema_snapshot(),
                                duration_ms,
                            }
                        });
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::Single(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::ExplainQueryPlan {
                        request_id,
                        sql,
                        params,
                    } => {
                        let started = Instant::now();
                        let outcome =
                            database
                                .explain_query_plan_with_params(&sql, &params)
                                .map(|rows| ExplainOutcome {
                                    rows,
                                    duration_ms: started.elapsed().as_millis() as u64,
                                });
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::Explain(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::ExecuteBatch {
                        request_id,
                        statements,
                        cancel_flag,
                    } => {
                        let outcome =
                            execute_batch_with_cancel(database.as_ref(), &statements, &cancel_flag);
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::Batch(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::FetchTableRows { request_id, query } => {
                        let outcome = database.fetch_table_rows(&query);
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::TablePage(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::UpdateTableCell {
                        request_id,
                        table_name,
                        locator,
                        column_name,
                        new_value,
                    } => {
                        let outcome = database
                            .update_table_cell(&table_name, &locator, &column_name, &new_value)
                            .map(|(values, locator)| UpdatedCellOutcome { values, locator });
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::UpdatedCell(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::InsertTableRow {
                        request_id,
                        table_name,
                        values,
                    } => {
                        let outcome = database.insert_table_row(&table_name, &values);
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::InsertedRow(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::DeleteTableRow {
                        request_id,
                        table_name,
                        locator,
                    } => {
                        let outcome = database.delete_table_row(&table_name, &locator);
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::DeletedRow(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::RunTransaction { request_id, action } => {
                        let res = match action {
                            TransactionAction::Begin => database.begin_transaction(),
                            TransactionAction::Commit => database.commit_transaction(),
                            TransactionAction::Rollback => database.rollback_transaction(),
                        };
                        let outcome = res.map(|()| TransactionOutcome {
                            schema: matches!(
                                action,
                                TransactionAction::Commit | TransactionAction::Rollback
                            )
                            .then(|| database.load_schema_snapshot()),
                        });
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::Transaction(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::RunIntegrityCheck { request_id, mode } => {
                        let outcome = database.run_integrity_check(mode);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::IntegrityCheck(outcome),
                            None,
                        );
                    }
                    WorkerTask::RunForeignKeyCheck { request_id } => {
                        let outcome = database.run_foreign_key_check();
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::ForeignKeyCheck(outcome),
                            None,
                        );
                    }
                    WorkerTask::BackupDatabase {
                        request_id,
                        destination,
                    } => {
                        let outcome = database.backup_to(&destination);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::Backup(outcome),
                            None,
                        );
                    }
                    WorkerTask::RestoreDatabase { request_id, source } => {
                        let outcome = database.restore_from(&source);
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::Restore(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::ImportCsv {
                        request_id,
                        request,
                    } => {
                        let outcome = database.import_csv(&request);
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::CsvImport(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::ValidateStatements {
                        request_id,
                        statements,
                    } => {
                        let issues = database.validate_statements(&statements);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::ValidatedStatements(issues),
                            None,
                        );
                    }
                    WorkerTask::RunMaintenance { request_id, op } => {
                        let outcome = database.run_maintenance(&op);
                        let in_tx = database.in_transaction();
                        worker_tx_flag.store(in_tx, Ordering::SeqCst);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::Maintenance(outcome),
                            Some(in_tx),
                        );
                    }
                    WorkerTask::InspectStats { request_id, kind } => {
                        let outcome = database.inspect_stats(kind);
                        deliver_response(
                            session_id,
                            request_id,
                            WorkerResponse::Inspection(outcome),
                            None,
                        );
                    }
                }
            }
        })
        .expect("failed to spawn DB worker thread")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::sqlite::SqliteBackend;

    #[test]
    fn batch_execution_respects_cancel_flag() {
        let backend = SqliteBackend::open_path(":memory:").expect("open in-memory db");
        backend
            .execute_with_params("CREATE TABLE log (n INTEGER);", &[])
            .expect("create table");

        let statements = vec![
            ("INSERT INTO log VALUES (1);".to_string(), Vec::new()),
            ("INSERT INTO log VALUES (2);".to_string(), Vec::new()),
        ];
        let cancel_flag = AtomicBool::new(true);

        let result = execute_batch_with_cancel(&backend, &statements, &cancel_flag);
        assert!(matches!(result, Err((1, DbError::Cancelled))));

        let count = backend
            .execute_with_params("SELECT COUNT(*) FROM log;", &[])
            .expect("select count");
        assert_eq!(count.rows[0][0], CellValue::Integer(0));
    }
}
