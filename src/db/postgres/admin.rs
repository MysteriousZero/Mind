use super::connection::{PostgresDatabase, map_pg_error, row_to_cells};
use crate::db::backend::{InspectionOutcome, InspectionReportKind};
use crate::db::error::DbResult;
use crate::db::query::{CellValue, QueryResult};
use std::time::Instant;

pub(super) fn admin_query_sql(kind: InspectionReportKind) -> &'static str {
    match kind {
        InspectionReportKind::DatabaseSize => {
            "SELECT
                current_database() AS database,
                pg_size_pretty(pg_database_size(current_database())) AS size_pretty,
                pg_database_size(current_database())::bigint AS size_bytes,
                current_setting('server_version') AS server_version"
        }
        InspectionReportKind::TableAndIndexSizes => {
            "SELECT
                n.nspname AS schema_name,
                c.relname AS relation_name,
                CASE c.relkind
                    WHEN 'r' THEN 'table'
                    WHEN 'p' THEN 'partitioned table'
                    WHEN 'm' THEN 'materialized view'
                    ELSE c.relkind::text
                END AS kind,
                pg_size_pretty(pg_total_relation_size(c.oid)) AS total_size,
                pg_size_pretty(pg_relation_size(c.oid)) AS table_size,
                pg_size_pretty(pg_indexes_size(c.oid)) AS indexes_size,
                pg_total_relation_size(c.oid)::bigint AS total_bytes,
                c.reltuples::bigint AS approx_rows
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE c.relkind IN ('r', 'p', 'm')
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
              AND n.nspname NOT LIKE 'pg_temp%'
            ORDER BY pg_total_relation_size(c.oid) DESC, n.nspname, c.relname"
        }
        InspectionReportKind::ActivityMonitor => {
            "SELECT
                pid,
                usename AS user_name,
                datname AS database,
                COALESCE(host(client_addr), '') AS client_addr,
                state,
                wait_event_type,
                wait_event,
                COALESCE(to_char(now() - query_start, 'HH24:MI:SS'), '') AS query_duration,
                COALESCE(to_char(now() - xact_start, 'HH24:MI:SS'), '') AS xact_duration,
                application_name,
                LEFT(COALESCE(query, ''), 250) AS query
            FROM pg_stat_activity
            WHERE datname = current_database() OR datname IS NULL
            ORDER BY
                CASE WHEN state = 'active' THEN 0 ELSE 1 END,
                query_start ASC NULLS LAST,
                pid"
        }
        InspectionReportKind::IdleInTransaction => {
            "SELECT
                pid,
                usename AS user_name,
                datname AS database,
                state,
                COALESCE(to_char(now() - state_change, 'HH24:MI:SS'), '') AS idle_duration,
                COALESCE(to_char(now() - xact_start, 'HH24:MI:SS'), '') AS xact_duration,
                wait_event_type,
                wait_event,
                application_name,
                LEFT(COALESCE(query, ''), 250) AS last_query
            FROM pg_stat_activity
            WHERE (datname = current_database() OR datname IS NULL)
              AND state IN ('idle in transaction', 'idle in transaction (aborted)')
            ORDER BY state_change ASC NULLS LAST, pid"
        }
        InspectionReportKind::IndexUsage => {
            "SELECT
                s.schemaname AS schema_name,
                s.relname AS table_name,
                s.indexrelname AS index_name,
                s.idx_scan,
                s.idx_tup_read,
                s.idx_tup_fetch,
                pg_size_pretty(pg_relation_size(s.indexrelid)) AS index_size,
                pg_relation_size(s.indexrelid)::bigint AS size_bytes,
                i.indisunique AS is_unique,
                i.indisprimary AS is_primary
            FROM pg_stat_user_indexes s
            JOIN pg_index i ON i.indexrelid = s.indexrelid
            ORDER BY s.idx_scan DESC, pg_relation_size(s.indexrelid) DESC, s.schemaname, s.relname"
        }
        InspectionReportKind::UnusedIndexes => {
            "SELECT
                s.schemaname AS schema_name,
                s.relname AS table_name,
                s.indexrelname AS index_name,
                s.idx_scan,
                pg_size_pretty(pg_relation_size(s.indexrelid)) AS index_size,
                pg_relation_size(s.indexrelid)::bigint AS size_bytes,
                i.indisunique AS is_unique,
                pg_get_indexdef(s.indexrelid) AS index_definition
            FROM pg_stat_user_indexes s
            JOIN pg_index i ON i.indexrelid = s.indexrelid
            WHERE s.idx_scan = 0
              AND NOT i.indisprimary
            ORDER BY pg_relation_size(s.indexrelid) DESC, s.schemaname, s.relname, s.indexrelname"
        }
        InspectionReportKind::TableScanStats => {
            "SELECT
                schemaname AS schema_name,
                relname AS table_name,
                seq_scan,
                seq_tup_read,
                COALESCE(idx_scan, 0) AS idx_scan,
                COALESCE(idx_tup_fetch, 0) AS idx_tup_fetch,
                n_live_tup,
                n_dead_tup,
                n_tup_ins,
                n_tup_upd,
                n_tup_del,
                COALESCE(to_char(GREATEST(last_vacuum, last_autovacuum), 'YYYY-MM-DD HH24:MI:SS'), '') AS last_vacuum,
                COALESCE(to_char(GREATEST(last_analyze, last_autoanalyze), 'YYYY-MM-DD HH24:MI:SS'), '') AS last_analyze
            FROM pg_stat_user_tables
            ORDER BY seq_scan DESC, n_dead_tup DESC, schemaname, relname"
        }
        InspectionReportKind::LockAndBlocking => {
            "SELECT
                a.pid,
                a.usename AS user_name,
                a.state,
                l.locktype,
                COALESCE(n.nspname || '.' || c.relname, '') AS relation,
                l.mode,
                l.granted,
                pg_blocking_pids(a.pid)::text AS blocked_by_pids,
                COALESCE(to_char(now() - a.query_start, 'HH24:MI:SS'), '') AS query_duration,
                LEFT(COALESCE(a.query, ''), 250) AS query
            FROM pg_locks l
            JOIN pg_stat_activity a ON a.pid = l.pid
            LEFT JOIN pg_class c ON c.oid = l.relation
            LEFT JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE l.database = (SELECT oid FROM pg_database WHERE datname = current_database())
               OR l.database IS NULL
            ORDER BY
                l.granted ASC,
                cardinality(pg_blocking_pids(a.pid)) DESC,
                a.query_start ASC NULLS LAST,
                a.pid"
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
                    "Database {} size: {}",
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
                        .is_some_and(|c| matches!(c, CellValue::Text(s) if s == "active"))
                })
                .count();
            format!(
                "Activity monitor: {} session(s) ({active_count} active)",
                rows.len()
            )
        }
        InspectionReportKind::IdleInTransaction => {
            format!("Idle in transaction: {} session(s)", rows.len())
        }
        InspectionReportKind::IndexUsage => {
            format!("Index usage: {} index(es)", rows.len())
        }
        InspectionReportKind::UnusedIndexes => {
            format!("Unused indexes (0 scans): {} index(es)", rows.len())
        }
        InspectionReportKind::TableScanStats => {
            format!("Table scan statistics: {} table(s)", rows.len())
        }
        InspectionReportKind::LockAndBlocking => {
            let waiting = rows
                .iter()
                .filter(|r| {
                    r.get(6)
                        .is_some_and(|c| matches!(c, CellValue::Text(s) if s == "false"))
                })
                .count();
            format!(
                "Lock inspection: {} lock(s) ({waiting} waiting)",
                rows.len()
            )
        }
    }
}

impl PostgresDatabase {
    pub fn inspect_stats(&self, kind: InspectionReportKind) -> DbResult<InspectionOutcome> {
        let mut client = self.client.lock().expect("postgres client lock");
        let started = Instant::now();
        let sql = admin_query_sql(kind);

        let stmt = client.prepare(sql).map_err(|err| map_pg_error(sql, err))?;
        let columns: Vec<String> = stmt
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect();
        let raw_rows = client
            .query(&stmt, &[])
            .map_err(|err| map_pg_error(sql, err))?;

        let mut rows = Vec::with_capacity(raw_rows.len());
        for row in &raw_rows {
            rows.push(row_to_cells(row)?);
        }
        let duration_ms = started.elapsed().as_millis() as u64;
        let summary = format_admin_summary(kind, &rows);

        Ok(InspectionOutcome {
            summary,
            result: QueryResult {
                columns,
                rows,
                affected_rows: None,
            },
            duration_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::admin_query_sql;
    use crate::db::backend::InspectionReportKind;

    #[test]
    fn administration_queries_target_standard_postgres_catalogs() {
        assert!(admin_query_sql(InspectionReportKind::DatabaseSize).contains("pg_database_size"));
        assert!(
            admin_query_sql(InspectionReportKind::TableAndIndexSizes)
                .contains("pg_total_relation_size")
        );
        assert!(
            admin_query_sql(InspectionReportKind::ActivityMonitor).contains("pg_stat_activity")
        );
        assert!(
            admin_query_sql(InspectionReportKind::IdleInTransaction)
                .contains("idle in transaction")
        );
        assert!(admin_query_sql(InspectionReportKind::IndexUsage).contains("pg_stat_user_indexes"));
        assert!(admin_query_sql(InspectionReportKind::UnusedIndexes).contains("s.idx_scan = 0"));
        assert!(
            admin_query_sql(InspectionReportKind::TableScanStats).contains("pg_stat_user_tables")
        );
        assert!(
            admin_query_sql(InspectionReportKind::LockAndBlocking).contains("pg_blocking_pids")
        );
    }
}
