use super::connection::{MySqlDatabase, map_mysql_error, query_with_conn};
use super::schema_reader::quote_mysql_qualified;
use crate::db::backend::{
    IntegrityCheckMode, IntegrityCheckReport, MaintenanceOperation, MaintenanceReport,
};
use crate::db::error::{DbError, DbResult};
use mysql::prelude::Queryable;
use std::time::Instant;

pub(super) fn build_mysql_maintenance_sql(
    op: &MaintenanceOperation,
    fallback_tables: &[String],
) -> DbResult<Vec<String>> {
    match op {
        MaintenanceOperation::Analyze { target } => {
            let targets = resolve_targets(target.as_deref(), fallback_tables, "ANALYZE TABLE")?;
            Ok(vec![format!("ANALYZE TABLE {};", targets.join(", "))])
        }
        MaintenanceOperation::Vacuum { target } | MaintenanceOperation::Reindex { target, .. } => {
            let targets = resolve_targets(target.as_deref(), fallback_tables, "OPTIMIZE TABLE")?;
            Ok(vec![format!("OPTIMIZE TABLE {};", targets.join(", "))])
        }
        MaintenanceOperation::VacuumAnalyze { target } => {
            let targets = resolve_targets(target.as_deref(), fallback_tables, "OPTIMIZE TABLE")?;
            let list = targets.join(", ");
            Ok(vec![
                format!("OPTIMIZE TABLE {list};"),
                format!("ANALYZE TABLE {list};"),
            ])
        }
        MaintenanceOperation::RefreshMaterializedView { .. } => Err(DbError::UnsupportedOperation(
            "MySQL does not support materialized views.".into(),
        )),
    }
}

fn resolve_targets(
    target: Option<&str>,
    fallback_tables: &[String],
    op_name: &str,
) -> DbResult<Vec<String>> {
    if let Some(tbl) = target.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(vec![quote_mysql_qualified(tbl)]);
    }
    if fallback_tables.is_empty() {
        return Err(DbError::InvalidOperation(format!(
            "No tables found in the current database for {op_name}."
        )));
    }
    Ok(fallback_tables
        .iter()
        .map(|t| quote_mysql_qualified(t))
        .collect())
}

impl MySqlDatabase {
    pub fn run_maintenance(&self, op: &MaintenanceOperation) -> DbResult<MaintenanceReport> {
        if self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "MySQL maintenance statements cause an implicit commit. Commit or roll back the active transaction first.".into(),
            ));
        }

        let started = Instant::now();
        let mut conn = self.conn.lock().expect("mysql connection lock");

        let fallback_tables: Vec<String> = match op {
            MaintenanceOperation::Analyze { target }
            | MaintenanceOperation::Vacuum { target }
            | MaintenanceOperation::VacuumAnalyze { target }
            | MaintenanceOperation::Reindex { target, .. }
                if target.as_deref().map(str::trim).is_none_or(str::is_empty) =>
            {
                conn.query(
                    "SELECT table_name
                     FROM information_schema.tables
                     WHERE table_schema = DATABASE()
                       AND table_type = 'BASE TABLE'
                     ORDER BY table_name",
                )
                .map_err(|e| map_mysql_error("list MySQL tables for maintenance", e))?
            }
            _ => Vec::new(),
        };

        let statements = build_mysql_maintenance_sql(op, &fallback_tables)?;
        for sql in &statements {
            // Drain result sets returned by ANALYZE TABLE / OPTIMIZE TABLE.
            let _ = query_with_conn(&mut conn, sql, &[])?;
        }
        let duration_ms = started.elapsed().as_millis() as u64;

        Ok(MaintenanceReport {
            sql_executed: statements.join(" "),
            duration_ms,
        })
    }

    pub fn run_integrity_check(&self, mode: IntegrityCheckMode) -> DbResult<IntegrityCheckReport> {
        let started = Instant::now();
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let tables: Vec<String> = conn
            .query(
                "SELECT table_name
                 FROM information_schema.tables
                 WHERE table_schema = DATABASE()
                   AND table_type = 'BASE TABLE'
                 ORDER BY table_name",
            )
            .map_err(|e| map_mysql_error("list MySQL tables for integrity check", e))?;

        if tables.is_empty() {
            return Ok(IntegrityCheckReport {
                mode,
                ok: true,
                issues: Vec::new(),
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }

        let target_list = tables
            .iter()
            .map(|t| quote_mysql_qualified(t))
            .collect::<Vec<_>>()
            .join(", ");
        let option = match mode {
            IntegrityCheckMode::Quick => "QUICK",
            IntegrityCheckMode::Full => "EXTENDED",
        };
        let sql = format!("CHECK TABLE {target_list} {option}");
        let result = query_with_conn(&mut conn, &sql, &[])?;

        let mut issues = Vec::new();
        for row in &result.rows {
            let table = row.first().map(|c| c.display_text()).unwrap_or_default();
            let msg_type = row
                .get(2)
                .map(|c| c.display_text().to_ascii_lowercase())
                .unwrap_or_default();
            let msg_text = row.get(3).map(|c| c.display_text()).unwrap_or_default();
            if msg_type == "error"
                || msg_type == "warning"
                || (msg_type == "status" && !msg_text.eq_ignore_ascii_case("OK"))
            {
                issues.push(format!("{table}: [{msg_type}] {msg_text}"));
            }
        }

        Ok(IntegrityCheckReport {
            mode,
            ok: issues.is_empty(),
            issues,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::build_mysql_maintenance_sql;
    use crate::db::backend::MaintenanceOperation;

    #[test]
    fn builds_mysql_maintenance_statements() {
        let all = vec!["users".to_string(), "orders".to_string()];
        assert_eq!(
            build_mysql_maintenance_sql(&MaintenanceOperation::Analyze { target: None }, &all)
                .unwrap(),
            vec!["ANALYZE TABLE `users`, `orders`;"]
        );
        assert_eq!(
            build_mysql_maintenance_sql(
                &MaintenanceOperation::Vacuum {
                    target: Some("app.events".into())
                },
                &all
            )
            .unwrap(),
            vec!["OPTIMIZE TABLE `app`.`events`;"]
        );
        assert_eq!(
            build_mysql_maintenance_sql(
                &MaintenanceOperation::VacuumAnalyze {
                    target: Some("users".into())
                },
                &all
            )
            .unwrap(),
            vec!["OPTIMIZE TABLE `users`;", "ANALYZE TABLE `users`;"]
        );
        assert!(
            build_mysql_maintenance_sql(
                &MaintenanceOperation::RefreshMaterializedView {
                    view_name: "mv".into(),
                    concurrently: false
                },
                &all
            )
            .is_err()
        );
    }
}
