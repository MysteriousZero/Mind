use super::helpers::build_explain_command;
use crate::db::error::{DbError, DbResult};
use crate::db::mongodb::bson_conv::docs_to_query_result;
use crate::db::mongodb::parser::MongoCommand;
use crate::db::mongodb::uri::map_mongo_err;
use crate::db::query::QueryResult;
use mongodb::bson::{Document, doc};
use mongodb::{Client, ClientSession, Database};

fn require_no_tx(op: &str, active: bool) -> DbResult<()> {
    if active {
        Err(DbError::InvalidOperation(format!(
            "Cannot execute `{op}` inside an active MongoDB transaction. Commit or roll back first."
        )))
    } else {
        Ok(())
    }
}

pub(super) async fn execute_write_or_ddl(
    client: &Client,
    active_db: &str,
    db: &Database,
    sess: Option<&mut ClientSession>,
    cmd: MongoCommand,
) -> DbResult<QueryResult> {
    match cmd {
        MongoCommand::InsertMany { collection, docs } => {
            if docs.is_empty() {
                return Ok(QueryResult {
                    columns: Vec::new(),
                    rows: Vec::new(),
                    affected_rows: Some(0),
                });
            }
            let coll = db.collection::<Document>(&collection);
            let res = if let Some(s) = sess {
                coll.insert_many(docs).session(&mut *s).await
            } else {
                coll.insert_many(docs).await
            }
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
            let res = match (many, sess) {
                (true, Some(s)) => coll.update_many(filter, update).session(&mut *s).await,
                (true, None) => coll.update_many(filter, update).await,
                (false, Some(s)) => coll.update_one(filter, update).session(&mut *s).await,
                (false, None) => coll.update_one(filter, update).await,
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
            let res = match (many, sess) {
                (true, Some(s)) => coll.delete_many(filter).session(&mut *s).await,
                (true, None) => coll.delete_many(filter).await,
                (false, Some(s)) => coll.delete_one(filter).session(&mut *s).await,
                (false, None) => coll.delete_one(filter).await,
            }
            .map_err(|e| map_mongo_err("delete", e))?;
            Ok(QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                affected_rows: Some(res.deleted_count as usize),
            })
        }
        MongoCommand::Explain { verbosity, inner } => {
            require_no_tx("explain", sess.is_some())?;
            let explain_doc = build_explain_command(&inner, &verbosity)?;
            let resp = db
                .run_command(explain_doc)
                .await
                .map_err(|e| map_mongo_err("explain", e))?;
            Ok(docs_to_query_result(&[resp], None))
        }
        MongoCommand::CreateCollection { name, options } => {
            require_no_tx("createCollection", sess.is_some())?;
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
            require_no_tx("dropCollection", sess.is_some())?;
            let resp = db
                .run_command(doc! { "drop": name })
                .await
                .map_err(|e| map_mongo_err("dropCollection", e))?;
            Ok(docs_to_query_result(&[resp], None))
        }
        MongoCommand::RenameCollection { old_name, new_name } => {
            require_no_tx("renameCollection", sess.is_some())?;
            let from = format!("{}.{}", active_db, old_name);
            let to = format!("{}.{}", active_db, new_name);
            let resp = client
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
            require_no_tx("createIndex", sess.is_some())?;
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
            require_no_tx("dropIndex", sess.is_some())?;
            let resp = db
                .run_command(doc! { "dropIndexes": collection, "index": index_name })
                .await
                .map_err(|e| map_mongo_err("dropIndexes", e))?;
            Ok(docs_to_query_result(&[resp], None))
        }
        _ => unreachable!("non-write/ddl command routed to execute_write_or_ddl"),
    }
}
