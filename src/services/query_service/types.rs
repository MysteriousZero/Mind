use super::worker_protocol::WorkerResponse;
use crate::db::error::DbError;
use crate::db::error::DbResult;
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult, RowLocator};
use crate::db::schema::SchemaSnapshot;
use gtk::glib;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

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

pub(super) fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

pub(super) fn register_callback(session_id: u64, callback: Box<dyn FnOnce(WorkerResponse)>) -> u64 {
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

pub(super) fn cancel_callback(request_id: u64) {
    PENDING_CALLBACKS.with(|pending| {
        pending.borrow_mut().remove(&request_id);
    });
}

pub(super) fn set_tx_listener(session_id: u64, handler: TxListener) {
    TX_LISTENERS.with(|listeners| {
        listeners.borrow_mut().insert(session_id, handler);
    });
}

pub(super) fn deliver_response(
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
            let listener =
                TX_LISTENERS.with(|listeners| listeners.borrow().get(&session_id).cloned());
            if let Some(cb) = listener {
                cb(in_tx);
            }
        }
    });
}

pub(super) fn clear_session_callbacks(session_id: u64) {
    PENDING_CALLBACKS.with(|pending| {
        pending
            .borrow_mut()
            .retain(|_, entry| entry.session_id != session_id);
    });
    TX_LISTENERS.with(|listeners| {
        listeners.borrow_mut().remove(&session_id);
    });
}

pub(super) type BatchCallbackError = (usize, DbError);
