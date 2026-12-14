use super::connection::{PostgresDatabase, map_pg_error};
use super::schema_reader::{quote_pg_ident, quote_pg_qualified};
use crate::db::backend::{MaintenanceOperation, MaintenanceReport};
use crate::db::error::{DbError, DbResult};
use std::time::Instant;

fn non_transactional_op_label(op: &MaintenanceOperation) -> Option<&'static str> {
    match op {
        MaintenanceOperation::Vacuum { .. } => Some("VACUUM"),
        MaintenanceOperation::VacuumAnalyze { .. } => Some("VACUUM (ANALYZE)"),
        MaintenanceOperation::Reindex {
            target: None,
            concurrently: false,
        } => Some("REINDEX DATABASE"),
        MaintenanceOperation::Reindex {
            concurrently: true, ..
        } => Some("REINDEX CONCURRENTLY"),
        MaintenanceOperation::RefreshMaterializedView {
            concurrently: true, ..
        } => Some("REFRESH MATERIALIZED VIEW CONCURRENTLY"),
        MaintenanceOperation::Analyze { .. }
        | MaintenanceOperation::Reindex {
            target: Some(_),
            concurrently: false,
        }
        | MaintenanceOperation::RefreshMaterializedView {
            concurrently: false, ..
        } => None,
    }
}

pub(super) fn build_pg_maintenance_sql(
    op: &MaintenanceOperation,
    current_database: &str,
) -> DbResult<String> {
    let sql = match op {
        MaintenanceOperation::Analyze { target } => match target
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(tbl) => format!("ANALYZE {};", quote_pg_qualified(tbl)),
            None => "ANALYZE;".to_string(),
        },
        MaintenanceOperation::Vacuum { target } => match target
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(tbl) => format!("VACUUM {};", quote_pg_qualified(tbl)),
            None => "VACUUM;".to_string(),
        },
        MaintenanceOperation::VacuumAnalyze { target } => match target
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(tbl) => format!("VACUUM (ANALYZE) {};", quote_pg_qualified(tbl)),
            None => "VACUUM (ANALYZE);".to_string(),
        },
        MaintenanceOperation::Reindex {
            target,
            concurrently,
        } => {
            let conc = if *concurrently { " CONCURRENTLY" } else { "" };
            match target
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(tbl) => format!("REINDEX TABLE{conc} {};", quote_pg_qualified(tbl)),
                None => format!(
                    "REINDEX DATABASE{conc} {};",
                    quote_pg_ident(current_database)
                ),
            }
        }
        MaintenanceOperation::RefreshMaterializedView {
            view_name,
            concurrently,
        } => {
            let trimmed = view_name.trim();
            if trimmed.is_empty() {
                return Err(DbError::InvalidOperation(
                    "Select a materialized view to refresh.".to_string(),
                ));
            }
            let conc = if *concurrently { " CONCURRENTLY" } else { "" };
            format!(
                "REFRESH MATERIALIZED VIEW{conc} {};",
                quote_pg_qualified(trimmed)
            )
        }
    };
    Ok(sql)
}

impl PostgresDatabase {
    pub fn run_maintenance(&self, op: &MaintenanceOperation) -> DbResult<MaintenanceReport> {
        if let Some(op_label) = non_transactional_op_label(op)
            && self.in_transaction()
        {
            return Err(DbError::InvalidOperation(format!(
                "{op_label} cannot run inside a transaction block. Commit or roll back the active transaction first."
            )));
        }

        let mut client = self.client.lock().expect("postgres client lock");
        let current_db: String = if matches!(op, MaintenanceOperation::Reindex { target: None, .. }) {
            client
                .query_one("SELECT current_database()", &[])
                .map_err(|err| map_pg_error("SELECT current_database()", err))?
                .get(0)
        } else {
            String::new()
        };

        let sql = build_pg_maintenance_sql(op, &current_db)?;
        let started = Instant::now();
        client
            .batch_execute(&sql)
            .map_err(|err| map_pg_error(&sql, err))?;
        let duration_ms = started.elapsed().as_millis() as u64;

        Ok(MaintenanceReport {
            sql_executed: sql,
            duration_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{build_pg_maintenance_sql, non_transactional_op_label};
    use crate::db::backend::MaintenanceOperation;

    #[test]
    fn builds_safe_postgres_maintenance_statements_and_tx_guards() {
        let analyze_all = MaintenanceOperation::Analyze { target: None };
        assert_eq!(
            build_pg_maintenance_sql(&analyze_all, "app").unwrap(),
            "ANALYZE;"
        );
        assert_eq!(non_transactional_op_label(&analyze_all), None);

        let vacuum_tbl = MaintenanceOperation::Vacuum {
            target: Some("billing.invoices".to_string()),
        };
        assert_eq!(
            build_pg_maintenance_sql(&vacuum_tbl, "app").unwrap(),
            "VACUUM \"billing\".\"invoices\";"
        );
        assert_eq!(non_transactional_op_label(&vacuum_tbl), Some("VACUUM"));

        let vac_an = MaintenanceOperation::VacuumAnalyze { target: None };
        assert_eq!(
            build_pg_maintenance_sql(&vac_an, "app").unwrap(),
            "VACUUM (ANALYZE);"
        );
        assert_eq!(
            non_transactional_op_label(&vac_an),
            Some("VACUUM (ANALYZE)")
        );

        let reindex_db = MaintenanceOperation::Reindex {
            target: None,
            concurrently: true,
        };
        assert_eq!(
            build_pg_maintenance_sql(&reindex_db, "my_app").unwrap(),
            "REINDEX DATABASE CONCURRENTLY \"my_app\";"
        );
        assert_eq!(
            non_transactional_op_label(&reindex_db),
            Some("REINDEX CONCURRENTLY")
        );

        let refresh = MaintenanceOperation::RefreshMaterializedView {
            view_name: "analytics.daily_rollup".to_string(),
            concurrently: true,
        };
        assert_eq!(
            build_pg_maintenance_sql(&refresh, "app").unwrap(),
            "REFRESH MATERIALIZED VIEW CONCURRENTLY \"analytics\".\"daily_rollup\";"
        );
        assert_eq!(
            non_transactional_op_label(&refresh),
            Some("REFRESH MATERIALIZED VIEW CONCURRENTLY")
        );
    }
}
