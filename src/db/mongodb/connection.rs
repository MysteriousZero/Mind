#[path = "connection_exec.rs"]
mod exec;
#[path = "connection_exec_write.rs"]
mod exec_write;
#[path = "connection_helpers.rs"]
mod helpers;

use super::bson_conv::bson_to_cell;
use super::parser::{MongoCommand, parse_mongo_command};
use super::tls::build_mongo_tls;
use super::uri::{apply_driver_options, build_mongo_uri, map_mongo_err, safe_uri_error};
use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult};
pub(super) use helpers::SessionCheckout;
use helpers::build_explain_command;
#[cfg(test)]
pub(super) use helpers::parse_cursor_batch;
use mongodb::bson::doc;
use mongodb::options::{ClientOptions, Tls};
use mongodb::{Client, ClientSession, Database};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::runtime::Runtime;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub struct MongoDatabase {
    pub(super) runtime: Runtime,
    pub(super) client: Client,
    pub(super) active_db: String,
    uri: String,
    pub(super) tls: Option<Tls>,
    session: Mutex<Option<ClientSession>>,
    in_tx: AtomicBool,
}

impl MongoDatabase {
    pub fn open_config(config: &ConnectionConfig) -> DbResult<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| {
                DbError::InvalidOperation(format!("Failed to start Tokio runtime: {e}"))
            })?;

        let uri = build_mongo_uri(config)?;
        let tls = build_mongo_tls(config)?;

        let mut opts = runtime
            .block_on(async { ClientOptions::parse(&uri).await })
            .map_err(|e| safe_uri_error(&uri, e))?;
        opts.connect_timeout = Some(CONNECT_TIMEOUT);
        opts.server_selection_timeout = Some(CONNECT_TIMEOUT);
        if let Some(tls_opt) = tls {
            opts.tls = Some(tls_opt);
        }
        apply_driver_options(&mut opts, config)?;

        let default_db = config
            .param("database")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| opts.default_database.clone())
            .unwrap_or_else(|| "test".to_string());

        let effective_tls = opts.tls.clone();
        let client = {
            let _guard = runtime.enter();
            Client::with_options(opts)
        }
        .map_err(|e| DbError::InvalidOperation(format!("MongoDB client error: {e}")))?;

        runtime
            .block_on(async {
                client
                    .database(&default_db)
                    .run_command(doc! { "ping": 1 })
                    .await
            })
            .map_err(|e| DbError::InvalidOperation(format!("MongoDB connection failed: {e}")))?;

        Ok(Self {
            runtime,
            client,
            active_db: default_db,
            uri,
            tls: effective_tls,
            session: Mutex::new(None),
            in_tx: AtomicBool::new(false),
        })
    }

    /// Returns the raw connection URI, including embedded credentials, for passing to
    /// external tools (`mongodump`/`mongorestore`) via `0o600` temporary config files.
    pub(super) fn raw_uri(&self) -> String {
        self.uri.clone()
    }

    pub(super) fn db(&self) -> Database {
        self.client.database(&self.active_db)
    }

    pub fn in_transaction(&self) -> bool {
        self.in_tx.load(Ordering::SeqCst)
    }

    pub(super) fn checkout_session(&self) -> DbResult<SessionCheckout<'_>> {
        let sess = self.session.lock().expect("mongo session lock").take();
        if self.in_transaction() && sess.is_none() {
            return Err(DbError::InvalidOperation(
                "Active MongoDB transaction has no associated session.".into(),
            ));
        }
        Ok(SessionCheckout {
            slot: &self.session,
            session: sess,
        })
    }

    pub fn begin_transaction(&self) -> DbResult<()> {
        let mut guard = self.session.lock().expect("mongo session lock");
        if guard.is_some() {
            return Err(DbError::InvalidOperation(
                "A MongoDB transaction is already active.".into(),
            ));
        }
        let mut sess = self
            .runtime
            .block_on(async { self.client.start_session().await })
            .map_err(|e| map_mongo_err("start_session", e))?;
        self.runtime
            .block_on(async { sess.start_transaction().await })
            .map_err(|e| {
                DbError::InvalidOperation(format!(
                    "MongoDB transactions require a replica set or sharded cluster: {e}"
                ))
            })?;
        *guard = Some(sess);
        self.in_tx.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn commit_transaction(&self) -> DbResult<()> {
        let mut guard = self.session.lock().expect("mongo session lock");
        let Some(mut sess) = guard.take() else {
            self.in_tx.store(false, Ordering::SeqCst);
            return Err(DbError::InvalidOperation(
                "No active MongoDB transaction to commit.".into(),
            ));
        };
        self.in_tx.store(false, Ordering::SeqCst);
        self.runtime
            .block_on(async { sess.commit_transaction().await })
            .map_err(|e| map_mongo_err("commit_transaction", e))
    }

    pub fn rollback_transaction(&self) -> DbResult<()> {
        let mut guard = self.session.lock().expect("mongo session lock");
        let Some(mut sess) = guard.take() else {
            self.in_tx.store(false, Ordering::SeqCst);
            return Err(DbError::InvalidOperation(
                "No active MongoDB transaction to abort.".into(),
            ));
        };
        self.in_tx.store(false, Ordering::SeqCst);
        self.runtime
            .block_on(async { sess.abort_transaction().await })
            .map_err(|e| map_mongo_err("abort_transaction", e))
    }

    pub fn execute_with_params(&self, sql: &str, params: &[CellValue]) -> DbResult<QueryResult> {
        if !params.is_empty() {
            return Err(DbError::UnsupportedOperation(
                "MongoDB does not support SQL-style bind parameters; embed values directly in the MQL command.".into(),
            ));
        }
        let cmd = parse_mongo_command(sql)?;
        self.execute_parsed(cmd)
    }

    pub fn explain_query_plan_with_params(
        &self,
        sql: &str,
        params: &[CellValue],
    ) -> DbResult<Vec<ExplainPlanRow>> {
        if !params.is_empty() {
            return Err(DbError::UnsupportedOperation(
                "MongoDB does not support SQL-style bind parameters.".into(),
            ));
        }
        let cmd = parse_mongo_command(sql)?;
        let (inner, verbosity) = match cmd {
            MongoCommand::Explain { verbosity, inner } => (*inner, verbosity),
            other => (other, "executionStats".to_string()),
        };
        let explain_cmd = build_explain_command(&inner, &verbosity)?;
        let resp = self
            .runtime
            .block_on(async { self.db().run_command(explain_cmd).await })
            .map_err(|e| map_mongo_err("explain", e))?;

        let mut rows = Vec::new();
        for (i, (k, v)) in resp.iter().enumerate() {
            rows.push(ExplainPlanRow {
                id: i as i64,
                parent: 0,
                detail: format!("{k}: {}", bson_to_cell(v).display_text()),
            });
        }
        Ok(rows)
    }
}
