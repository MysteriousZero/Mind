use super::connection::Database;
use crate::db::backend::{
    InspectionOutcome, InspectionReportKind, MaintenanceOperation, MaintenanceReport,
};
use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, QueryResult};
use std::time::Instant;

fn format_bytes(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b < 1024.0 {
        format!("{bytes} B")
    } else if b < 1024.0 * 1024.0 {
        format!("{:.1} KB", b / 1024.0)
    } else if b < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} MB", b / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", b / (1024.0 * 1024.0 * 1024.0))
    }
}

fn quote_sqlite_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

impl Database {
    pub fn run_maintenance(&self, op: &MaintenanceOperation) -> DbResult<MaintenanceReport> {
        let started = Instant::now();
        let sql = match op {
            MaintenanceOperation::Analyze { target } => match target
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(tbl) => format!("ANALYZE {};", quote_sqlite_ident(tbl)),
                None => "ANALYZE;".to_string(),
            },
            MaintenanceOperation::Vacuum { target } => {
                if self.in_transaction() {
                    return Err(DbError::InvalidOperation(
                        "VACUUM cannot run inside a transaction block. Commit or roll back first."
                            .to_string(),
                    ));
                }
                if target
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|s| !s.is_empty())
                {
                    return Err(DbError::InvalidOperation(
                        "SQLite VACUUM operates on the entire database; leave target set to Entire Database."
                            .to_string(),
                    ));
                }
                "VACUUM;".to_string()
            }
            MaintenanceOperation::VacuumAnalyze { target } => {
                if self.in_transaction() {
                    return Err(DbError::InvalidOperation(
                        "VACUUM cannot run inside a transaction block. Commit or roll back first."
                            .to_string(),
                    ));
                }
                match target
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(tbl) => format!("VACUUM; ANALYZE {};", quote_sqlite_ident(tbl)),
                    None => "VACUUM; ANALYZE;".to_string(),
                }
            }
            MaintenanceOperation::Reindex {
                target,
                concurrently,
            } => {
                if *concurrently {
                    return Err(DbError::InvalidOperation(
                        "SQLite does not support REINDEX CONCURRENTLY.".to_string(),
                    ));
                }
                match target
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(tbl) => format!("REINDEX {};", quote_sqlite_ident(tbl)),
                    None => "REINDEX;".to_string(),
                }
            }
            MaintenanceOperation::RefreshMaterializedView { .. } => {
                return Err(DbError::UnsupportedOperation(
                    "SQLite does not support materialized views.".to_string(),
                ));
            }
        };

        self.connection.execute_batch(&sql)?;
        let duration_ms = started.elapsed().as_millis() as u64;

        Ok(MaintenanceReport {
            sql_executed: sql,
            duration_ms,
        })
    }

    pub fn inspect_stats(&self, kind: InspectionReportKind) -> DbResult<InspectionOutcome> {
        let started = Instant::now();
        match kind {
            InspectionReportKind::DatabaseSize => {
                let page_size: i64 =
                    self.connection
                        .query_row("PRAGMA page_size;", [], |r| r.get(0))?;
                let page_count: i64 =
                    self.connection
                        .query_row("PRAGMA page_count;", [], |r| r.get(0))?;
                let freelist: i64 =
                    self.connection
                        .query_row("PRAGMA freelist_count;", [], |r| r.get(0))?;
                let total_bytes = page_size.saturating_mul(page_count);
                let pretty = format_bytes(total_bytes);
                let duration_ms = started.elapsed().as_millis() as u64;

                Ok(InspectionOutcome {
                    summary: format!("SQLite database size: {pretty} ({page_count} page(s))"),
                    result: QueryResult {
                        columns: vec![
                            "size_pretty".to_string(),
                            "size_bytes".to_string(),
                            "page_size".to_string(),
                            "page_count".to_string(),
                            "freelist_pages".to_string(),
                        ],
                        rows: vec![vec![
                            CellValue::Text(pretty),
                            CellValue::Integer(total_bytes),
                            CellValue::Integer(page_size),
                            CellValue::Integer(page_count),
                            CellValue::Integer(freelist),
                        ]],
                        affected_rows: None,
                    },
                    duration_ms,
                })
            }
            InspectionReportKind::TableAndIndexSizes => {
                // Use dbstat if compiled into SQLite; fall back to sqlite_schema object inventory otherwise.
                let dbstat_res = self.execute(
                    "SELECT
                        s.name AS relation_name,
                        s.type AS kind,
                        SUM(d.pgsize) AS size_bytes
                     FROM sqlite_schema s
                     JOIN dbstat d ON d.name = s.name
                     WHERE s.type IN ('table', 'index')
                       AND s.name NOT LIKE 'sqlite_%'
                     GROUP BY s.name, s.type
                     ORDER BY size_bytes DESC, s.name;",
                );

                let result = match dbstat_res {
                    Ok(mut res) => {
                        res.columns.push("size_pretty".to_string());
                        for row in &mut res.rows {
                            let bytes = match row.get(2) {
                                Some(CellValue::Integer(n)) => *n,
                                _ => 0,
                            };
                            row.push(CellValue::Text(format_bytes(bytes)));
                        }
                        res
                    }
                    Err(_) => self.execute(
                        "SELECT
                            name AS relation_name,
                            type AS kind,
                            tbl_name AS parent_table
                         FROM sqlite_schema
                         WHERE type IN ('table', 'index')
                           AND name NOT LIKE 'sqlite_%'
                         ORDER BY type, name;",
                    )?,
                };
                let duration_ms = started.elapsed().as_millis() as u64;
                let summary = format!("Table and index inspection: {} item(s)", result.rows.len());

                Ok(InspectionOutcome {
                    summary,
                    result,
                    duration_ms,
                })
            }
            InspectionReportKind::ActivityMonitor
            | InspectionReportKind::IdleInTransaction
            | InspectionReportKind::IndexUsage
            | InspectionReportKind::UnusedIndexes
            | InspectionReportKind::TableScanStats
            | InspectionReportKind::LockAndBlocking => Err(DbError::UnsupportedOperation(
                "PostgreSQL administration statistics views are only supported for PostgreSQL connections."
                    .to_string(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Database;
    use crate::db::backend::{InspectionReportKind, MaintenanceOperation};

    #[test]
    fn sqlite_maintenance_and_size_inspection_work_with_transaction_guards() {
        let db = Database::open(":memory:").expect("open in-memory db");
        db.execute("CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT);")
            .expect("create table");
        db.execute("CREATE INDEX idx_items_name ON items(name);")
            .expect("create index");

        let an = db
            .run_maintenance(&MaintenanceOperation::Analyze {
                target: Some("items".to_string()),
            })
            .expect("analyze items");
        assert_eq!(an.sql_executed, "ANALYZE \"items\";");

        let reidx = db
            .run_maintenance(&MaintenanceOperation::Reindex {
                target: None,
                concurrently: false,
            })
            .expect("reindex");
        assert_eq!(reidx.sql_executed, "REINDEX;");

        let vac = db
            .run_maintenance(&MaintenanceOperation::VacuumAnalyze { target: None })
            .expect("vacuum analyze");
        assert_eq!(vac.sql_executed, "VACUUM; ANALYZE;");

        db.begin_transaction().expect("begin tx");
        assert!(
            db.run_maintenance(&MaintenanceOperation::Vacuum { target: None })
                .is_err()
        );
        db.rollback_transaction().expect("rollback tx");

        let db_size = db
            .inspect_stats(InspectionReportKind::DatabaseSize)
            .expect("db size");
        assert_eq!(db_size.result.rows.len(), 1);

        let rel_sizes = db
            .inspect_stats(InspectionReportKind::TableAndIndexSizes)
            .expect("rel sizes");
        assert!(rel_sizes.result.rows.len() >= 2);
    }
}
