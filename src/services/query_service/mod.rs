mod worker;

use self::worker::{WorkerResponse, WorkerTask, spawn_worker};
use crate::db::backend::{
    BackendCapabilities, BackupReport, CancelToken, CsvImportReport, CsvImportRequest,
    DatabaseBackend, ForeignKeyCheckReport, InspectionOutcome, InspectionReportKind,
    IntegrityCheckMode, IntegrityCheckReport, MaintenanceOperation, MaintenanceReport,
    RestoreReport,
};
use crate::db::error::{DbError, DbResult};
use crate::db::query::{
    CellValue, ExplainPlanRow, QueryResult, RowLocator, SqlStatementIssue, TablePage, TableQuery,
};
use crate::db::schema::SchemaSnapshot;
use gtk::glib;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

pub struct SingleQueryOutcome {
    pub result: QueryResult,
    pub schema: DbResult<SchemaSnapshot>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone)]
pub struct ExplainOutcome {
    pub rows: Vec<ExplainPlanRow>,
    pub duration_ms: u64,
}

pub fn format_duration_ms(ms: u64) -> String {
    if ms == 0 {
        "< 1 ms".to_string()
    } else if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.2} s", ms as f64 / 1000.0)
    }
}

#[derive(Debug, Clone)]
pub struct StatementExecutionSummary {
    pub index: usize,
    pub affected_rows: Option<usize>,
    pub row_count: Option<usize>,
    pub duration_ms: u64,
}

pub struct BatchQueryOutcome {
    pub last_result: QueryResult,
    pub total_statements: usize,
    pub total_affected: usize,
    pub summaries: Vec<StatementExecutionSummary>,
    pub duration_ms: u64,
    pub schema: DbResult<SchemaSnapshot>,
}

pub struct UpdatedCellOutcome {
    pub values: Vec<CellValue>,
    pub locator: RowLocator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionAction {
    Begin,
    Commit,
    Rollback,
}

pub struct TransactionOutcome {
    pub schema: Option<DbResult<SchemaSnapshot>>,
}

struct PendingEntry {
    session_id: u64,
    callback: Box<dyn FnOnce(WorkerResponse)>,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

type TxListener = Rc<dyn Fn(bool)>;

thread_local! {
    static PENDING_CALLBACKS: RefCell<HashMap<u64, PendingEntry>> = RefCell::new(HashMap::new());
    static TX_LISTENERS: RefCell<HashMap<u64, TxListener>> = RefCell::new(HashMap::new());
}

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn register_callback(session_id: u64, callback: Box<dyn FnOnce(WorkerResponse)>) -> u64 {
    let request_id = next_id();
    PENDING_CALLBACKS.with(|pending| {
        pending.borrow_mut().insert(
            request_id,
            PendingEntry {
                session_id,
                callback,
            },
        );
    });
    request_id
}

pub(self) fn deliver_response(
    session_id: u64,
    request_id: u64,
    response: WorkerResponse,
    in_tx_update: Option<bool>,
) {
    glib::idle_add_once(move || {
        let entry = PENDING_CALLBACKS.with(|pending| pending.borrow_mut().remove(&request_id));
        if let Some(entry) = entry {
            (entry.callback)(response);
        }
        if let Some(in_tx) = in_tx_update {
            let listener = TX_LISTENERS.with(|listeners| listeners.borrow().get(&session_id).cloned());
            if let Some(cb) = listener {
                cb(in_tx);
            }
        }
    });
}

fn clear_session_callbacks(session_id: u64) {
    PENDING_CALLBACKS.with(|pending| {
        pending
            .borrow_mut()
            .retain(|_, entry| entry.session_id != session_id);
    });
    TX_LISTENERS.with(|listeners| {
        listeners.borrow_mut().remove(&session_id);
    });
}

pub struct DbSession {
    session_id: u64,
    driver_id: &'static str,
    capabilities: BackendCapabilities,
    sender: Option<mpsc::Sender<WorkerTask>>,
    cancel_token: Box<dyn CancelToken>,
    cancel_flag: Arc<AtomicBool>,
    in_transaction: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl DbSession {
    pub fn start(database: Box<dyn DatabaseBackend>) -> Self {
        let session_id = next_id();
        let driver_id = database.driver_id();
        let capabilities = database.capabilities();
        let cancel_token = database.cancel_token();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let in_transaction = Arc::new(AtomicBool::new(database.in_transaction()));
        let worker_tx_flag = in_transaction.clone();
        let (tx, rx) = mpsc::channel::<WorkerTask>();
        let worker = spawn_worker(session_id, database, rx, worker_tx_flag);

        Self {
            session_id,
            driver_id,
            capabilities,
            sender: Some(tx),
            cancel_token,
            cancel_flag,
            in_transaction,
            worker: Some(worker),
        }
    }

    pub fn driver_id(&self) -> &'static str {
        self.driver_id
    }

    pub fn capabilities(&self) -> BackendCapabilities {
        self.capabilities
    }

    pub fn in_transaction(&self) -> bool {
        self.in_transaction.load(Ordering::SeqCst)
    }

    pub fn set_on_transaction_changed(&self, handler: impl Fn(bool) + 'static) {
        let sid = self.session_id;
        TX_LISTENERS.with(|listeners| {
            listeners.borrow_mut().insert(sid, Rc::new(handler));
        });
    }

    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.cancel_token.cancel();
    }

    fn dispatch(
        &self,
        reset_cancel: bool,
        make_task: impl FnOnce(u64) -> WorkerTask,
        on_response: impl FnOnce(WorkerResponse) + 'static,
    ) {
        if reset_cancel {
            self.cancel_flag.store(false, Ordering::SeqCst);
        }
        let request_id = register_callback(self.session_id, Box::new(on_response));
        let task = make_task(request_id);
        if let Some(sender) = &self.sender
            && sender.send(task).is_err()
        {
            PENDING_CALLBACKS.with(|pending| {
                pending.borrow_mut().remove(&request_id);
            });
        }
    }

    pub fn load_schema<F>(&self, on_done: F)
    where
        F: FnOnce(DbResult<SchemaSnapshot>) + 'static,
    {
        self.dispatch(
            true,
            |request_id| WorkerTask::LoadSchema { request_id },
            move |response| {
                if let WorkerResponse::Schema(result) = response {
                    on_done(result);
                }
            },
        );
    }

    #[allow(dead_code)]
    pub fn execute_single<F>(&self, sql: String, on_done: F)
    where
        F: FnOnce(DbResult<SingleQueryOutcome>) + 'static,
    {
        self.execute_single_with_params(sql, Vec::new(), on_done);
    }

    pub fn execute_single_with_params<F>(&self, sql: String, params: Vec<CellValue>, on_done: F)
    where
        F: FnOnce(DbResult<SingleQueryOutcome>) + 'static,
    {
        self.dispatch(
            true,
            |request_id| WorkerTask::ExecuteSingle {
                request_id,
                sql,
                params,
            },
            move |response| {
                if let WorkerResponse::Single(result) = response {
                    on_done(result);
                }
            },
        );
    }

    #[allow(dead_code)]
    pub fn explain_query_plan<F>(&self, sql: String, on_done: F)
    where
        F: FnOnce(DbResult<ExplainOutcome>) + 'static,
    {
        self.explain_query_plan_with_params(sql, Vec::new(), on_done);
    }

    pub fn explain_query_plan_with_params<F>(
        &self,
        sql: String,
        params: Vec<CellValue>,
        on_done: F,
    ) where
        F: FnOnce(DbResult<ExplainOutcome>) + 'static,
    {
        self.dispatch(
            true,
            |request_id| WorkerTask::ExplainQueryPlan {
                request_id,
                sql,
                params,
            },
            move |response| {
                if let WorkerResponse::Explain(result) = response {
                    on_done(result);
                }
            },
        );
    }

    pub fn execute_batch<F>(&self, statements: Vec<(String, Vec<CellValue>)>, on_done: F)
    where
        F: FnOnce(Result<BatchQueryOutcome, (usize, DbError)>) + 'static,
    {
        let cancel_flag = self.cancel_flag.clone();
        self.dispatch(
            true,
            |request_id| WorkerTask::ExecuteBatch {
                request_id,
                statements,
                cancel_flag,
            },
            move |response| {
                if let WorkerResponse::Batch(result) = response {
                    on_done(result);
                }
            },
        );
    }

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

impl Drop for DbSession {
    fn drop(&mut self) {
        self.cancel();
        clear_session_callbacks(self.session_id);
        self.sender.take();
        // Detach worker handle so closing a busy DB never blocks the GTK UI thread.
        self.worker.take();
    }
}
