use super::bson_conv::{cell_to_bson, docs_to_query_result};
use super::connection::MongoDatabase;
use super::uri::{collect_cursor, map_mongo_err};
use crate::db::backend::{
    CsvImportReport, CsvImportRequest, InspectionOutcome, InspectionReportKind,
    MaintenanceOperation, MaintenanceReport,
};
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, QueryResult};
use mongodb::bson::{Document, doc};
use mongodb::results::CollectionType;
use std::collections::HashSet;
use std::time::Instant;

impl MongoDatabase {
    pub fn import_csv(&self, request: &CsvImportRequest) -> DbResult<CsvImportReport> {
        let coll_name = request.table_name.trim();
        if coll_name.is_empty() {
            return Err(DbError::InvalidOperation(
                "Target collection name cannot be empty.".into(),
            ));
        }
        if request.columns.is_empty() {
            return Err(DbError::InvalidOperation(
                "CSV import requires at least one column.".into(),
            ));
        }
        let mut seen = HashSet::new();
        for (col_name, _) in &request.columns {
            let trimmed = col_name.trim();
            if trimmed.is_empty() {
                return Err(DbError::InvalidOperation(
                    "Column name cannot be empty.".into(),
                ));
            }
            if !seen.insert(trimmed.to_string()) {
                return Err(DbError::InvalidOperation(format!(
                    "Duplicate field name: {trimmed}"
                )));
            }
        }

        let started = Instant::now();
        let mut docs = Vec::with_capacity(request.rows.len());
        for (row_idx, row_values) in request.rows.iter().enumerate() {
            if row_values.len() != request.columns.len() {
                return Err(DbError::InvalidOperation(format!(
                    "Row {} has {} values, expected {}.",
                    row_idx + 1,
                    row_values.len(),
                    request.columns.len()
                )));
            }
            let mut doc = Document::new();
            for ((col_name, _), val) in request.columns.iter().zip(row_values.iter()) {
                doc.insert(
                    col_name.trim(),
                    cell_to_bson(val, col_name.trim() == "_id")?,
                );
            }
            docs.push(doc);
        }

        let mut checkout = self.checkout_session()?;
        let (rows_imported, created_table) = self.runtime.block_on(async {
            let db = self.db();
            let mut created = false;
            if request.create_table {
                if checkout.session.is_some() {
                    return Err(DbError::InvalidOperation(
                        "Cannot create a new collection inside an active MongoDB transaction. Commit or roll back first.".into(),
                    ));
                }
                db.create_collection(coll_name)
                    .await
                    .map_err(|e| map_mongo_err("createCollection", e))?;
                created = true;
            }
            let imported = if docs.is_empty() {
                0
            } else {
                let total = docs.len();
                let coll = db.collection::<Document>(coll_name);
                let res = if let Some(s) = checkout.session.as_mut() {
                    coll.insert_many(docs).session(&mut *s).await
                } else {
                    coll.insert_many(docs).await
                }
                .map_err(|e| format_insert_many_error(total, e))?;
                res.inserted_ids.len()
            };
            Ok::<(usize, bool), DbError>((imported, created))
        })?;

        let schema = self.load_schema_snapshot();
        Ok(CsvImportReport {
            table_name: coll_name.to_string(),
            rows_imported,
            created_table,
            schema,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    pub fn run_maintenance(&self, op: &MaintenanceOperation) -> DbResult<MaintenanceReport> {
        let msg = match op {
            MaintenanceOperation::Analyze { .. } => {
                "SQL ANALYZE is not applicable to MongoDB. Use `db.<collection>.validate()` or collection stats inspection instead."
            }
            MaintenanceOperation::Vacuum { .. } | MaintenanceOperation::VacuumAnalyze { .. } => {
                "SQL VACUUM is not applicable to MongoDB. Use explicit `compact` in the command editor if storage reclamation is required."
            }
            MaintenanceOperation::Reindex { .. } => {
                "Generic SQL REINDEX is disabled for MongoDB due to replica-set and version restrictions. Use explicit index management instead."
            }
            MaintenanceOperation::RefreshMaterializedView { .. } => {
                "MongoDB does not support SQL materialized views."
            }
        };
        Err(DbError::UnsupportedOperation(msg.into()))
    }

    pub fn inspect_stats(&self, kind: InspectionReportKind) -> DbResult<InspectionOutcome> {
        let started = Instant::now();
        let db = self.db();

        let (summary, result) = self.runtime.block_on(async {
            match kind {
                InspectionReportKind::DatabaseSize => {
                    let stats = db
                        .run_command(doc! { "dbStats": 1 })
                        .await
                        .map_err(|e| map_mongo_err("dbStats", e))?;
                    let res = docs_to_query_result(&[stats], None);
                    Ok::<(String, QueryResult), DbError>((
                        format!("Database '{}' statistics", self.active_db),
                        res,
                    ))
                }
                InspectionReportKind::TableAndIndexSizes => {
                    let names = list_non_view_collections(&db).await?;
                    let mut rows = Vec::new();
                    for name in names {
                        let s = db
                            .run_command(doc! { "collStats": &name })
                            .await
                            .map_err(|e| map_mongo_err(&format!("collStats '{name}'"), e))?;
                        let count = s
                            .get_i64("count")
                            .or_else(|_| s.get_i32("count").map(i64::from))
                            .unwrap_or(0);
                        let size = s
                            .get_i64("size")
                            .or_else(|_| s.get_i32("size").map(i64::from))
                            .unwrap_or(0);
                        let idx_size = s
                            .get_i64("totalIndexSize")
                            .or_else(|_| s.get_i32("totalIndexSize").map(i64::from))
                            .unwrap_or(0);
                        rows.push(vec![
                            CellValue::Text(name),
                            CellValue::Integer(count),
                            CellValue::Integer(size),
                            CellValue::Integer(idx_size),
                        ]);
                    }
                    let count = rows.len();
                    Ok((
                        format!("Collection & index sizes: {count} collection(s)"),
                        QueryResult {
                            columns: vec![
                                "collection".into(),
                                "documents".into(),
                                "data_bytes".into(),
                                "index_bytes".into(),
                            ],
                            rows,
                            affected_rows: None,
                        },
                    ))
                }
                InspectionReportKind::ActivityMonitor | InspectionReportKind::LockAndBlocking => {
                    let resp = self
                        .client
                        .database("admin")
                        .run_command(doc! { "currentOp": 1 })
                        .await
                        .map_err(|e| map_mongo_err("currentOp", e))?;
                    let docs: Vec<Document> = resp
                        .get_array("inprog")
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_document().cloned())
                                .collect()
                        })
                        .unwrap_or_default();
                    let len = docs.len();
                    Ok((
                        format!("Current operations: {len} active"),
                        docs_to_query_result(&docs, None),
                    ))
                }
                InspectionReportKind::IndexUsage | InspectionReportKind::UnusedIndexes => {
                    let names = list_non_view_collections(&db).await?;
                    let mut all_docs = Vec::new();
                    for name in names {
                        let cursor = db
                            .collection::<Document>(&name)
                            .aggregate([doc! { "$indexStats": {} }])
                            .await
                            .map_err(|e| map_mongo_err(&format!("$indexStats '{name}'"), e))?;
                        let mut docs = collect_cursor(cursor).await?;
                        for d in &mut docs {
                            d.insert("collection", name.clone());
                        }
                        all_docs.extend(docs);
                    }
                    let only_unused = matches!(kind, InspectionReportKind::UnusedIndexes);
                    if only_unused {
                        all_docs.retain(|d| {
                            d.get_document("accesses")
                                .ok()
                                .and_then(|a| {
                                    a.get_i64("ops")
                                        .or_else(|_| a.get_i32("ops").map(i64::from))
                                        .ok()
                                })
                                .unwrap_or(0)
                                == 0
                        });
                    }
                    let count = all_docs.len();
                    let label = if only_unused {
                        format!("Unused indexes: {count} index(es)")
                    } else {
                        format!("Index usage: {count} index(es)")
                    };
                    Ok((label, docs_to_query_result(&all_docs, None)))
                }
                InspectionReportKind::IdleInTransaction | InspectionReportKind::TableScanStats => {
                    let resp = db
                        .run_command(doc! { "serverStatus": 1 })
                        .await
                        .map_err(|e| map_mongo_err("serverStatus", e))?;
                    Ok((
                        "MongoDB server status".to_string(),
                        docs_to_query_result(&[resp], None),
                    ))
                }
            }
        })?;

        Ok(InspectionOutcome {
            summary,
            result,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }
}

fn format_insert_many_error(total: usize, err: mongodb::error::Error) -> DbError {
    if let mongodb::error::ErrorKind::BulkWrite(ref bw) = *err.kind
        && let Some(&first_failed_idx) = bw.write_errors.keys().min()
    {
        return DbError::InvalidOperation(format!(
            "MongoDB CSV import partially failed after inserting {first_failed_idx} of {total} document(s): {err}"
        ));
    }
    map_mongo_err("insertMany", err)
}

async fn list_non_view_collections(db: &mongodb::Database) -> DbResult<Vec<String>> {
    let mut cursor = db
        .list_collections()
        .await
        .map_err(|e| map_mongo_err("listCollections", e))?;
    let mut names = Vec::new();
    while cursor
        .advance()
        .await
        .map_err(|e| map_mongo_err("listCollections cursor", e))?
    {
        let spec = cursor
            .deserialize_current()
            .map_err(|e| map_mongo_err("collection spec", e))?;
        if !spec.name.starts_with("system.") && spec.collection_type != CollectionType::View {
            names.push(spec.name);
        }
    }
    Ok(names)
}
