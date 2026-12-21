use super::worker_protocol::{WorkerResponse, WorkerTask, execute_batch_with_cancel};
use super::{
    ExplainOutcome, SingleQueryOutcome, TransactionAction, TransactionOutcome, UpdatedCellOutcome,
    deliver_response,
};
use crate::db::backend::DatabaseBackend;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Instant;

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
    use super::execute_batch_with_cancel;
    use crate::db::backend::DatabaseBackend;
    use crate::db::error::DbError;
    use crate::db::query::CellValue;
    use crate::db::sqlite::SqliteBackend;
    use std::sync::atomic::AtomicBool;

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
