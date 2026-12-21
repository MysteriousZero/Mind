use super::bson_conv::{bson_to_cell, docs_to_query_result};
use super::command::{MongoCommand, parse_mongo_command};
use super::tls::build_mongo_tls;
use super::uri::{build_mongo_uri, collect_cursor, map_mongo_err};
use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, ExplainPlanRow, QueryResult};
use mongodb::bson::{Document, doc};
use mongodb::options::ClientOptions;
use mongodb::{Client, Database};
use std::time::Duration;
use tokio::runtime::Runtime;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub struct MongoDatabase {
    pub(super) runtime: Runtime,
    pub(super) client: Client,
    pub(super) active_db: String,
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
            .map_err(|e| DbError::InvalidOperation(format!("Invalid MongoDB URI: {e}")))?;
        opts.connect_timeout = Some(CONNECT_TIMEOUT);
        opts.server_selection_timeout = Some(CONNECT_TIMEOUT);
        if let Some(tls_opt) = tls {
            opts.tls = Some(tls_opt);
        }

        let default_db = config
            .param("database")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| opts.default_database.clone())
            .unwrap_or_else(|| "test".to_string());

        let client = Client::with_options(opts)
            .map_err(|e| DbError::InvalidOperation(format!("MongoDB client error: {e}")))?;

        // Verify server reachability & credentials immediately.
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
        })
    }

    pub(super) fn db(&self) -> Database {
        self.client.database(&self.active_db)
    }

    pub fn execute_with_params(&self, sql: &str, _params: &[CellValue]) -> DbResult<QueryResult> {
        let cmd = parse_mongo_command(sql)?;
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
                    limit,
                } => {
                    let coll = db.collection::<Document>(&collection);
                    let mut find = coll.find(filter);
                    if let Some(proj) = projection {
                        find = find.projection(proj);
                    }
                    if let Some(lim) = limit {
                        find = find.limit(lim);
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
                    let count = docs.len();
                    if count == 0 {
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
            }
        })
    }

    pub fn explain_query_plan_with_params(
        &self,
        sql: &str,
        _params: &[CellValue],
    ) -> DbResult<Vec<ExplainPlanRow>> {
        let cmd = parse_mongo_command(sql)?;
        let inner = match cmd {
            MongoCommand::Find {
                collection,
                filter,
                limit,
                ..
            } => {
                let mut d = doc! { "find": collection, "filter": filter };
                if let Some(lim) = limit {
                    d.insert("limit", lim);
                }
                d
            }
            MongoCommand::Count { collection, filter } => {
                doc! { "count": collection, "query": filter }
            }
            MongoCommand::Aggregate {
                collection,
                pipeline,
            } => {
                doc! { "aggregate": collection, "pipeline": pipeline, "cursor": {} }
            }
            MongoCommand::RunCommand(d) => d,
            _ => {
                return Err(DbError::InvalidOperation(
                    "EXPLAIN supports find, count, aggregate, or JSON commands.".into(),
                ));
            }
        };

        let explain_cmd = doc! { "explain": inner, "verbosity": "executionStats" };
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
