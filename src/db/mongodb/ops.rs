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

        let rows_imported = if docs.is_empty() {
            0
        } else {
            self.runtime.block_on(async {
                let res = self
                    .db()
                    .collection::<Document>(coll_name)
                    .insert_many(docs)
                    .await
                    .map_err(|e| map_mongo_err("insertMany", e))?;
                Ok::<usize, DbError>(res.inserted_ids.len())
            })?
        };

        let schema = self.load_schema_snapshot();
        Ok(CsvImportReport {
            table_name: coll_name.to_string(),
            rows_imported,
            created_table: request.create_table,
            schema,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    pub fn run_maintenance(&self, op: &MaintenanceOperation) -> DbResult<MaintenanceReport> {
        let started = Instant::now();
        let db = self.db();

        let target_colls: Vec<String> = match op {
            MaintenanceOperation::RefreshMaterializedView { .. } => {
                return Err(DbError::UnsupportedOperation(
                    "MongoDB does not support materialized views.".into(),
                ));
            }
            MaintenanceOperation::Analyze { target }
            | MaintenanceOperation::Vacuum { target }
            | MaintenanceOperation::VacuumAnalyze { target }
            | MaintenanceOperation::Reindex { target, .. } => {
                if let Some(t) = target.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    vec![t.to_string()]
                } else {
                    self.runtime.block_on(async {
                        db.list_collection_names()
                            .await
                            .map_err(|e| map_mongo_err("listCollections", e))
                    })?
                }
            }
        };

        if target_colls.is_empty() {
            return Err(DbError::InvalidOperation(
                "No collections found in the active database.".into(),
            ));
        }

        let cmd_name = match op {
            MaintenanceOperation::Analyze { .. } => "validate",
            MaintenanceOperation::Vacuum { .. } | MaintenanceOperation::VacuumAnalyze { .. } => {
                "compact"
            }
            MaintenanceOperation::Reindex { .. } => "reIndex",
            MaintenanceOperation::RefreshMaterializedView { .. } => unreachable!(),
        };

        self.runtime.block_on(async {
            for coll in &target_colls {
                db.run_command(doc! { cmd_name: coll })
                    .await
                    .map_err(|e| map_mongo_err(cmd_name, e))?;
            }
            Ok::<(), DbError>(())
        })?;

        Ok(MaintenanceReport {
            sql_executed: format!("{cmd_name} on {}", target_colls.join(", ")),
            duration_ms: started.elapsed().as_millis() as u64,
        })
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
                    let names = db
                        .list_collection_names()
                        .await
                        .map_err(|e| map_mongo_err("listCollections", e))?;
                    let mut rows = Vec::new();
                    for name in names {
                        if name.starts_with("system.") {
                            continue;
                        }
                        if let Ok(s) = db.run_command(doc! { "collStats": &name }).await {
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
                    let names = db
                        .list_collection_names()
                        .await
                        .map_err(|e| map_mongo_err("listCollections", e))?;
                    let mut all_docs = Vec::new();
                    for name in names {
                        if name.starts_with("system.") {
                            continue;
                        }
                        if let Ok(cursor) = db
                            .collection::<Document>(&name)
                            .aggregate([doc! { "$indexStats": {} }])
                            .await
                            && let Ok(mut docs) = collect_cursor(cursor).await
                        {
                            for d in &mut docs {
                                d.insert("collection", name.clone());
                            }
                            all_docs.extend(docs);
                        }
                    }
                    let count = all_docs.len();
                    Ok((
                        format!("Index usage: {count} index(es)"),
                        docs_to_query_result(&all_docs, None),
                    ))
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
