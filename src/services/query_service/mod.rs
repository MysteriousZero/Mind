mod ops;
mod types;
mod worker;
mod worker_protocol;

pub use types::{
    BatchQueryOutcome, ExplainOutcome, SingleQueryOutcome, StatementExecutionSummary,
    TransactionAction, TransactionOutcome, UpdatedCellOutcome, format_duration_ms,
};

use self::types::{
    BatchCallbackError, cancel_callback, clear_session_callbacks, deliver_response, next_id,
    register_callback, set_tx_listener,
};
use self::worker::spawn_worker;
use self::worker_protocol::{WorkerResponse, WorkerTask};
use crate::db::backend::{BackendCapabilities, CancelToken, DatabaseBackend};
use crate::db::error::DbResult;
use crate::db::query::CellValue;
use crate::db::schema::SchemaSnapshot;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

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
        set_tx_listener(self.session_id, Rc::new(handler));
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
            cancel_callback(request_id);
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

    pub fn explain_query_plan_with_params<F>(&self, sql: String, params: Vec<CellValue>, on_done: F)
    where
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
        F: FnOnce(Result<BatchQueryOutcome, BatchCallbackError>) + 'static,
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
