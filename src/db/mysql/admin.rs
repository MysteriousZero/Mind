use super::connection::{MySqlDatabase, query_with_conn};
use crate::db::backend::{InspectionOutcome, InspectionReportKind};
use crate::db::error::DbResult;
use crate::db::query::CellValue;
use std::time::Instant;

pub(super) fn mysql_admin_query_sql(kind: InspectionReportKind) -> &'static str {
    match kind {
        InspectionReportKind::DatabaseSize => {
            "SELECT
                DATABASE() AS database_name,
                ROUND(COALESCE(SUM(data_length + index_length), 0) / 1024 / 1024, 2) AS size_mb,
                COALESCE(SUM(data_length + index_length), 0) AS size_bytes,
                VERSION() AS server_version
             FROM information_schema.tables
             WHERE table_schema = DATABASE()"
        }
        InspectionReportKind::TableAndIndexSizes => {
            "SELECT
                table_schema AS schema_name,
                table_name AS relation_name,
                table_type AS kind,
                ROUND((data_length + index_length) / 1024 / 1024, 2) AS total_mb,
                ROUND(data_length / 1024 / 1024, 2) AS data_mb,
                ROUND(index_length / 1024 / 1024, 2) AS index_mb,
                (data_length + index_length) AS total_bytes,
                table_rows AS approx_rows
             FROM information_schema.tables
             WHERE table_schema = DATABASE()
             ORDER BY (data_length + index_length) DESC, table_name"
        }
        InspectionReportKind::ActivityMonitor => {
            "SELECT
                id AS pid,
                user AS user_name,
                db AS database_name,
                host AS client_addr,
                command,
                time AS duration_sec,
                state,
                LEFT(COALESCE(info, ''), 250) AS query
             FROM information_schema.processlist
             WHERE db = DATABASE() OR db IS NULL
             ORDER BY
                CASE WHEN command = 'Query' THEN 0 ELSE 1 END,
                time DESC,
                id"
        }
        InspectionReportKind::IdleInTransaction => {
            "SELECT
                t.trx_mysql_thread_id AS pid,
                p.user AS user_name,
                p.db AS database_name,
                t.trx_state AS state,
                t.trx_started AS started_at,
                TIMESTAMPDIFF(SECOND, t.trx_started, NOW()) AS duration_sec,
                t.trx_rows_locked AS rows_locked,
                LEFT(COALESCE(t.trx_query, p.info, ''), 250) AS last_query
             FROM information_schema.innodb_trx t
             LEFT JOIN information_schema.processlist p
               ON p.id = t.trx_mysql_thread_id
             ORDER BY t.trx_started ASC"
        }
        InspectionReportKind::IndexUsage => {
            "SELECT
                object_schema AS schema_name,
                object_name AS table_name,
                index_name,
                count_star AS total_ops,
                count_read,
                count_fetch,
                count_insert,
                count_update,
                count_delete
             FROM performance_schema.table_io_waits_summary_by_index_usage
             WHERE object_schema = DATABASE()
               AND index_name IS NOT NULL
             ORDER BY count_star DESC, object_name, index_name"
        }
        InspectionReportKind::UnusedIndexes => {
            "SELECT
                object_schema AS schema_name,
                object_name AS table_name,
                index_name,
                count_star AS total_ops
             FROM performance_schema.table_io_waits_summary_by_index_usage
             WHERE object_schema = DATABASE()
               AND index_name IS NOT NULL
               AND index_name <> 'PRIMARY'
               AND count_star = 0
             ORDER BY object_name, index_name"
        }
        InspectionReportKind::TableScanStats => {
            "SELECT
                object_schema AS schema_name,
                object_name AS table_name,
                count_read,
                count_fetch,
                count_insert,
                count_update,
                count_delete
             FROM performance_schema.table_io_waits_summary_by_table
             WHERE object_schema = DATABASE()
             ORDER BY count_read DESC, object_name"
        }
        InspectionReportKind::LockAndBlocking => {
            "SELECT
                w.requesting_engine_transaction_id AS waiting_trx_id,
                w.blocking_engine_transaction_id AS blocking_trx_id,
                r.trx_mysql_thread_id AS waiting_pid,
                b.trx_mysql_thread_id AS blocking_pid,
                LEFT(COALESCE(r.trx_query, ''), 250) AS waiting_query,
                LEFT(COALESCE(b.trx_query, ''), 250) AS blocking_query
             FROM performance_schema.data_lock_waits w
             LEFT JOIN information_schema.innodb_trx r
               ON r.trx_id = w.requesting_engine_transaction_id
             LEFT JOIN information_schema.innodb_trx b
               ON b.trx_id = w.blocking_engine_transaction_id"
        }
    }
}

fn format_admin_summary(kind: InspectionReportKind, rows: &[Vec<CellValue>]) -> String {
    match kind {
        InspectionReportKind::DatabaseSize => {
            if let Some(first) = rows.first()
                && first.len() >= 2
            {
                format!(
                    "Database {} size: {} MB",
                    first[0].display_text(),
                    first[1].display_text()
                )
            } else {
                "Database size".to_string()
            }
        }
        InspectionReportKind::TableAndIndexSizes => {
            format!("Table & index sizes: {} relation(s)", rows.len())
        }
        InspectionReportKind::ActivityMonitor => {
            let active_count = rows
                .iter()
                .filter(|r| {
                    r.get(4)
                        .is_some_and(|c| matches!(c, CellValue::Text(s) if s == "Query"))
                })
                .count();
            format!(
                "Activity monitor: {} session(s) ({active_count} active)",
                rows.len()
            )
        }
        InspectionReportKind::IdleInTransaction => {
            format!("Active InnoDB transactions: {} session(s)", rows.len())
        }
        InspectionReportKind::IndexUsage => {
            format!("Index usage: {} index(es)", rows.len())
        }
        InspectionReportKind::UnusedIndexes => {
            format!("Unused indexes (0 ops): {} index(es)", rows.len())
        }
        InspectionReportKind::TableScanStats => {
            format!("Table I/O statistics: {} table(s)", rows.len())
        }
        InspectionReportKind::LockAndBlocking => {
            format!("Lock waits: {} blocking wait(s)", rows.len())
        }
    }
}

impl MySqlDatabase {
    pub fn inspect_stats(&self, kind: InspectionReportKind) -> DbResult<InspectionOutcome> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let started = Instant::now();
        let sql = mysql_admin_query_sql(kind);
        let result = query_with_conn(&mut conn, sql, &[])?;
        let duration_ms = started.elapsed().as_millis() as u64;
        let summary = format_admin_summary(kind, &result.rows);
        Ok(InspectionOutcome {
            summary,
            result,
            duration_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::mysql_admin_query_sql;
    use crate::db::backend::InspectionReportKind;

    #[test]
    fn administration_queries_target_mysql_catalogs() {
        assert!(
            mysql_admin_query_sql(InspectionReportKind::DatabaseSize)
                .contains("information_schema.tables")
        );
        assert!(
            mysql_admin_query_sql(InspectionReportKind::TableAndIndexSizes)
                .contains("index_length")
        );
        assert!(
            mysql_admin_query_sql(InspectionReportKind::ActivityMonitor)
                .contains("information_schema.processlist")
        );
        assert!(
            mysql_admin_query_sql(InspectionReportKind::IdleInTransaction)
                .contains("information_schema.innodb_trx")
        );
        assert!(
            mysql_admin_query_sql(InspectionReportKind::IndexUsage)
                .contains("table_io_waits_summary_by_index_usage")
        );
        assert!(
            mysql_admin_query_sql(InspectionReportKind::UnusedIndexes).contains("count_star = 0")
        );
        assert!(
            mysql_admin_query_sql(InspectionReportKind::TableScanStats)
                .contains("table_io_waits_summary_by_table")
        );
        assert!(
            mysql_admin_query_sql(InspectionReportKind::LockAndBlocking)
                .contains("performance_schema.data_lock_waits")
        );
    }
}
