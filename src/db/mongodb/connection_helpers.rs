use crate::db::error::{DbError, DbResult};
use crate::db::mongodb::parser::MongoCommand;
use mongodb::bson::{Bson, Document, doc};
use mongodb::{ClientSession, Database};
use std::sync::Mutex;

pub(in crate::db::mongodb) fn parse_cursor_batch(
    resp: &Document,
    batch_key: &str,
) -> DbResult<(Vec<Document>, i64, String)> {
    let cursor_doc = resp.get_document("cursor").map_err(|_| {
        DbError::InvalidOperation(
            "Malformed MongoDB cursor response: missing 'cursor' document.".into(),
        )
    })?;
    let batch = cursor_doc.get_array(batch_key).map_err(|_| {
        DbError::InvalidOperation(format!(
            "Malformed MongoDB cursor response: missing '{batch_key}' array."
        ))
    })?;
    let cursor_id = cursor_doc
        .get_i64("id")
        .or_else(|_| cursor_doc.get_i32("id").map(i64::from))
        .map_err(|_| {
            DbError::InvalidOperation(
                "Malformed MongoDB cursor response: missing numeric cursor 'id'.".into(),
            )
        })?;
    let ns = cursor_doc.get_str("ns").unwrap_or("");
    let coll_name = ns.split_once('.').map_or(ns, |(_, c)| c).to_string();
    if cursor_id != 0 && coll_name.is_empty() {
        return Err(DbError::InvalidOperation(
            "Malformed MongoDB cursor response: non-zero cursor 'id' without a collection namespace."
                .into(),
        ));
    }
    let mut docs = Vec::with_capacity(batch.len());
    for item in batch {
        let doc = item.as_document().cloned().ok_or_else(|| {
            DbError::InvalidOperation(format!(
                "Malformed MongoDB cursor response: '{batch_key}' contains a non-document entry."
            ))
        })?;
        docs.push(doc);
    }
    Ok((docs, cursor_id, coll_name))
}

pub(super) async fn kill_mongo_cursor(db: &Database, coll_name: &str, cursor_id: i64) {
    if cursor_id != 0 && !coll_name.is_empty() {
        let _ = db
            .run_command(doc! {
                "killCursors": coll_name,
                "cursors": [cursor_id]
            })
            .await;
    }
}

pub(in crate::db::mongodb) struct SessionCheckout<'a> {
    pub(super) slot: &'a Mutex<Option<ClientSession>>,
    pub(in crate::db::mongodb) session: Option<ClientSession>,
}

impl Drop for SessionCheckout<'_> {
    fn drop(&mut self) {
        if let Some(s) = self.session.take()
            && let Ok(mut guard) = self.slot.lock()
        {
            *guard = Some(s);
        }
    }
}

pub(super) fn build_explain_command(cmd: &MongoCommand, verbosity: &str) -> DbResult<Document> {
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
        MongoCommand::RunCommand { command, .. } => command.clone(),
        _ => {
            return Err(DbError::InvalidOperation(
                "EXPLAIN supports find, countDocuments, distinct, aggregate, or JSON commands."
                    .into(),
            ));
        }
    };
    Ok(doc! { "explain": inner, "verbosity": verbosity })
}
