use super::MongoDatabase;
use super::exec_write::execute_write_or_ddl;
use super::helpers::{kill_mongo_cursor, parse_cursor_batch};
use crate::db::error::{DbError, DbResult};
use crate::db::mongodb::bson_conv::{bson_to_cell, docs_to_query_result};
use crate::db::mongodb::parser::{MAX_FIND_LIMIT, MongoCommand};
use crate::db::mongodb::uri::{collect_cursor, collect_session_cursor, map_mongo_err};
use crate::db::query::{CellValue, QueryResult};
use mongodb::bson::{Document, doc};

impl MongoDatabase {
    pub(super) fn execute_parsed(&self, cmd: MongoCommand) -> DbResult<QueryResult> {
        let db = self.db();
        let mut checkout = self.checkout_session()?;
        self.runtime.block_on(async {
            let sess = checkout.session.as_mut();
            let require_no_tx = |op: &str, active: bool| -> DbResult<()> {
                if active {
                    Err(DbError::InvalidOperation(format!(
                        "Cannot execute `{op}` inside an active MongoDB transaction. Commit or roll back first."
                    )))
                } else {
                    Ok(())
                }
            };

            match cmd {
                MongoCommand::ShowDatabases => {
                    require_no_tx("show dbs", sess.is_some())?;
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
                    require_no_tx("show collections", sess.is_some())?;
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
                MongoCommand::RunCommand { command, admin } => {
                    let op_name = if admin { "adminCommand" } else { "runCommand" };
                    require_no_tx(op_name, sess.is_some())?;
                    let target_db = if admin {
                        self.client.database("admin")
                    } else {
                        db.clone()
                    };
                    let resp = target_db
                        .run_command(command)
                        .await
                        .map_err(|e| map_mongo_err(op_name, e))?;
                    if resp.contains_key("cursor") {
                        let (mut docs, mut cursor_id, coll_name) =
                            parse_cursor_batch(&resp, "firstBatch")?;

                        while cursor_id != 0 && docs.len() < MAX_FIND_LIMIT as usize {
                            let more_res = target_db
                                .run_command(doc! {
                                    "getMore": cursor_id,
                                    "collection": &coll_name
                                })
                                .await
                                .map_err(|e| map_mongo_err("getMore", e));
                            let more = match more_res {
                                Ok(doc) => doc,
                                Err(err) => {
                                    kill_mongo_cursor(&target_db, &coll_name, cursor_id).await;
                                    return Err(err);
                                }
                            };
                            match parse_cursor_batch(&more, "nextBatch") {
                                Ok((next_docs, next_id, _)) => {
                                    docs.extend(next_docs);
                                    cursor_id = next_id;
                                }
                                Err(err) => {
                                    kill_mongo_cursor(&target_db, &coll_name, cursor_id).await;
                                    return Err(err);
                                }
                            }
                        }
                        if cursor_id != 0 {
                            kill_mongo_cursor(&target_db, &coll_name, cursor_id).await;
                        }
                        docs.truncate(MAX_FIND_LIMIT as usize);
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
                    let docs = if let Some(s) = sess {
                        let cursor = find.session(&mut *s).await.map_err(|e| map_mongo_err("find", e))?;
                        collect_session_cursor(cursor, s).await?
                    } else {
                        let cursor = find.await.map_err(|e| map_mongo_err("find", e))?;
                        collect_cursor(cursor).await?
                    };
                    Ok(docs_to_query_result(&docs, None))
                }
                MongoCommand::Count { collection, filter } => {
                    let coll = db.collection::<Document>(&collection);
                    let count = if let Some(s) = sess {
                        coll.count_documents(filter).session(&mut *s).await
                    } else {
                        coll.count_documents(filter).await
                    }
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
                    require_no_tx("estimatedDocumentCount", sess.is_some())?;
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
                    let coll = db.collection::<Document>(&collection);
                    let values = if let Some(s) = sess {
                        coll.distinct(&field, filter).session(&mut *s).await
                    } else {
                        coll.distinct(&field, filter).await
                    }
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
                    let coll = db.collection::<Document>(&collection);
                    let docs = if let Some(s) = sess {
                        let cursor = coll
                            .aggregate(pipeline)
                            .session(&mut *s)
                            .await
                            .map_err(|e| map_mongo_err("aggregate", e))?;
                        collect_session_cursor(cursor, s).await?
                    } else {
                        let cursor = coll
                            .aggregate(pipeline)
                            .await
                            .map_err(|e| map_mongo_err("aggregate", e))?;
                        collect_cursor(cursor).await?
                    };
                    Ok(docs_to_query_result(&docs, None))
                }
                other => execute_write_or_ddl(&self.client, &self.active_db, &db, sess, other).await,
            }
        })
    }
}
