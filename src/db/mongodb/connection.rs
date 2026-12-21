use super::bson_conv::{bson_to_cell, docs_to_query_result};
use super::parser::{MongoCommand, parse_mongo_command};
use super::tls::build_mongo_tls;
use super::uri::{
    apply_driver_options, build_mongo_uri, collect_cursor, map_mongo_err, safe_uri_error,
};
use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult};
use mongodb::bson::{Bson, Document, doc};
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

    pub(super) fn sanitized_or_raw_uri(&self) -> String {
        self.uri.clone()
    }

    pub(super) fn db(&self) -> Database {
        self.client.database(&self.active_db)
    }

    pub fn in_transaction(&self) -> bool {
        self.in_tx.load(Ordering::SeqCst)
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

    fn execute_parsed(&self, cmd: MongoCommand) -> DbResult<QueryResult> {
        let db = self.db();
        self.runtime.block_on(async {
            match cmd {
                MongoCommand::ShowDatabases => {
                    let names = self
                        .client
                        .list_database_names()
                        .await
                        .map_err(|e| map_mongo_err("listDatabases", e))?;
                    Ok(QueryResult {
                        columns: vec!["database".into()],
                        rows: names
                            .into_iter()
                            .map(|n| vec![CellValue::Text(n)])
                            .collect(),
                        affected_rows: None,
                    })
                }
                MongoCommand::ShowCollections => {
                    let names = db
                        .list_collection_names()
                        .await
                        .map_err(|e| map_mongo_err("listCollections", e))?;
                    Ok(QueryResult {
                        columns: vec!["collection".into()],
                        rows: names
                            .into_iter()
                            .map(|n| vec![CellValue::Text(n)])
                            .collect(),
                        affected_rows: None,
                    })
                }
                MongoCommand::RunCommand(doc_cmd) => {
                    let resp = db
                        .run_command(doc_cmd)
                        .await
                        .map_err(|e| map_mongo_err("runCommand", e))?;
                    if let Ok(cursor_doc) = resp.get_document("cursor")
                        && let Ok(batch) = cursor_doc.get_array("firstBatch")
                    {
                        let docs: Vec<Document> = batch
                            .iter()
                            .filter_map(|b| b.as_document().cloned())
                            .collect();
                        return Ok(docs_to_query_result(&docs, None));
                    }
                    Ok(docs_to_query_result(&[resp], None))
                }
                MongoCommand::Find {
                    collection,
                    filter,
                    projection,
                    sort,
                    skip,
                    limit,
                } => {
                    let coll = db.collection::<Document>(&collection);
                    let mut find = coll.find(filter).limit(limit);
                    if let Some(proj) = projection {
                        find = find.projection(proj);
                    }
                    if let Some(s) = sort {
                        find = find.sort(s);
                    }
                    if let Some(sk) = skip {
                        find = find.skip(sk);
                    }
                    let cursor = find.await.map_err(|e| map_mongo_err("find", e))?;
                    let docs = collect_cursor(cursor).await?;
                    Ok(docs_to_query_result(&docs, None))
                }
                MongoCommand::Count { collection, filter } => {
                    let count = db
                        .collection::<Document>(&collection)
                        .count_documents(filter)
                        .await
                        .map_err(|e| map_mongo_err("countDocuments", e))?;
                    Ok(QueryResult {
                        columns: vec!["count".into()],
                        rows: vec![vec![CellValue::Integer(
                            i64::try_from(count).unwrap_or(i64::MAX),
                        )]],
                        affected_rows: None,
                    })
                }
                MongoCommand::EstimatedCount { collection } => {
                    let count = db
                        .collection::<Document>(&collection)
                        .estimated_document_count()
                        .await
                        .map_err(|e| map_mongo_err("estimatedDocumentCount", e))?;
                    Ok(QueryResult {
                        columns: vec!["estimated_count".into()],
                        rows: vec![vec![CellValue::Integer(
                            i64::try_from(count).unwrap_or(i64::MAX),
                        )]],
                        affected_rows: None,
                    })
                }
                MongoCommand::Distinct {
                    collection,
                    field,
                    filter,
                } => {
                    let values = db
                        .collection::<Document>(&collection)
                        .distinct(&field, filter)
                        .await
                        .map_err(|e| map_mongo_err("distinct", e))?;
                    Ok(QueryResult {
                        columns: vec![field],
                        rows: values.iter().map(|v| vec![bson_to_cell(v)]).collect(),
                        affected_rows: None,
                    })
                }
                MongoCommand::Aggregate {
                    collection,
                    pipeline,
                } => {
                    let cursor = db
                        .collection::<Document>(&collection)
                        .aggregate(pipeline)
                        .await
                        .map_err(|e| map_mongo_err("aggregate", e))?;
                    let docs = collect_cursor(cursor).await?;
                    Ok(docs_to_query_result(&docs, None))
                }
                MongoCommand::InsertMany { collection, docs } => {
                    if docs.is_empty() {
                        return Ok(QueryResult {
                            columns: Vec::new(),
                            rows: Vec::new(),
                            affected_rows: Some(0),
                        });
                    }
                    let res = db
                        .collection::<Document>(&collection)
                        .insert_many(docs)
                        .await
                        .map_err(|e| map_mongo_err("insert", e))?;
                    Ok(QueryResult {
                        columns: Vec::new(),
                        rows: Vec::new(),
                        affected_rows: Some(res.inserted_ids.len()),
                    })
                }
                MongoCommand::Update {
                    collection,
                    filter,
                    update,
                    many,
                } => {
                    let coll = db.collection::<Document>(&collection);
                    let res = if many {
                        coll.update_many(filter, update).await
                    } else {
                        coll.update_one(filter, update).await
                    }
                    .map_err(|e| map_mongo_err("update", e))?;
                    Ok(QueryResult {
                        columns: Vec::new(),
                        rows: Vec::new(),
                        affected_rows: Some(res.modified_count as usize),
                    })
                }
                MongoCommand::Delete {
                    collection,
                    filter,
                    many,
                } => {
                    let coll = db.collection::<Document>(&collection);
                    let res = if many {
                        coll.delete_many(filter).await
                    } else {
                        coll.delete_one(filter).await
                    }
                    .map_err(|e| map_mongo_err("delete", e))?;
                    Ok(QueryResult {
                        columns: Vec::new(),
                        rows: Vec::new(),
                        affected_rows: Some(res.deleted_count as usize),
                    })
                }
                MongoCommand::Explain { verbosity, inner } => {
                    let explain_doc = build_explain_command(&inner, &verbosity)?;
                    let resp = db
                        .run_command(explain_doc)
                        .await
                        .map_err(|e| map_mongo_err("explain", e))?;
                    Ok(docs_to_query_result(&[resp], None))
                }
                MongoCommand::CreateCollection { name, options } => {
                    let mut cmd = doc! { "create": name };
                    for (k, v) in options {
                        cmd.insert(k, v);
                    }
                    let resp = db
                        .run_command(cmd)
                        .await
                        .map_err(|e| map_mongo_err("createCollection", e))?;
                    Ok(docs_to_query_result(&[resp], None))
                }
                MongoCommand::DropCollection { name } => {
                    let resp = db
                        .run_command(doc! { "drop": name })
                        .await
                        .map_err(|e| map_mongo_err("dropCollection", e))?;
                    Ok(docs_to_query_result(&[resp], None))
                }
                MongoCommand::RenameCollection { old_name, new_name } => {
                    let from = format!("{}.{}", self.active_db, old_name);
                    let to = format!("{}.{}", self.active_db, new_name);
                    let resp = self
                        .client
                        .database("admin")
                        .run_command(doc! { "renameCollection": from, "to": to })
                        .await
                        .map_err(|e| map_mongo_err("renameCollection", e))?;
                    Ok(docs_to_query_result(&[resp], None))
                }
                MongoCommand::CreateIndex {
                    collection,
                    keys,
                    options,
                } => {
                    let mut spec = doc! { "key": keys };
                    if !options.contains_key("name")
                        && let Some(key_doc) = spec.get_document("key").ok()
                    {
                        let auto_name = key_doc
                            .iter()
                            .map(|(k, v)| format!("{k}_{v}"))
                            .collect::<Vec<_>>()
                            .join("_");
                        spec.insert("name", auto_name);
                    }
                    for (k, v) in options {
                        spec.insert(k, v);
                    }
                    let resp = db
                        .run_command(doc! { "createIndexes": collection, "indexes": [spec] })
                        .await
                        .map_err(|e| map_mongo_err("createIndexes", e))?;
                    Ok(docs_to_query_result(&[resp], None))
                }
                MongoCommand::DropIndex {
                    collection,
                    index_name,
                } => {
                    let resp = db
                        .run_command(doc! { "dropIndexes": collection, "index": index_name })
                        .await
                        .map_err(|e| map_mongo_err("dropIndexes", e))?;
                    Ok(docs_to_query_result(&[resp], None))
                }
            }
        })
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

fn build_explain_command(cmd: &MongoCommand, verbosity: &str) -> DbResult<Document> {
    let inner = match cmd {
        MongoCommand::Find {
            collection,
            filter,
            projection,
            sort,
            skip,
            limit,
        } => {
            let mut d = doc! { "find": collection, "filter": filter.clone(), "limit": *limit };
            if let Some(p) = projection {
                d.insert("projection", p.clone());
            }
            if let Some(s) = sort {
                d.insert("sort", s.clone());
            }
            if let Some(sk) = skip {
                d.insert("skip", Bson::Int64(*sk as i64));
            }
            d
        }
        MongoCommand::Count { collection, filter } => {
            doc! { "count": collection, "query": filter.clone() }
        }
        MongoCommand::Distinct {
            collection,
            field,
            filter,
        } => {
            doc! { "distinct": collection, "key": field, "query": filter.clone() }
        }
        MongoCommand::Aggregate {
            collection,
            pipeline,
        } => {
            doc! { "aggregate": collection, "pipeline": pipeline.clone(), "cursor": {} }
        }
        MongoCommand::RunCommand(d) => d.clone(),
        _ => {
            return Err(DbError::InvalidOperation(
                "EXPLAIN supports find, countDocuments, distinct, aggregate, or JSON commands."
                    .into(),
            ));
        }
    };
    Ok(doc! { "explain": inner, "verbosity": verbosity })
}
