use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::format_duration_ms;
use crate::app::state::AppState;
use crate::db::backend::MaintenanceOperation;
use crate::ui::panels::results::ResultsPanel;
use gtk::{AlertDialog, ApplicationWindow, Label};

#[derive(Clone, Copy)]
pub(super) enum TargetMaintenanceKind {
    Analyze,
    Vacuum,
    VacuumAnalyze,
    Reindex,
}

impl TargetMaintenanceKind {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Analyze => "Analyze Table / Database",
            Self::Vacuum => "Vacuum Database",
            Self::VacuumAnalyze => "Vacuum and Analyze",
            Self::Reindex => "Reindex Table / Database",
        }
    }

    pub(super) fn action_label(self) -> &'static str {
        match self {
            Self::Analyze => "Run ANALYZE",
            Self::Vacuum => "Run VACUUM",
            Self::VacuumAnalyze => "Run VACUUM (ANALYZE)",
            Self::Reindex => "Run REINDEX",
        }
    }

    pub(super) fn guidance(self, driver_id: &str) -> &'static str {
        let is_postgres = driver_id == "postgres";
        let is_mysql = driver_id == "mysql";
        match self {
            Self::Analyze => {
                "Updates planner statistics so the query optimizer chooses accurate plans."
            }
            Self::Vacuum if is_mysql => {
                "Runs OPTIMIZE TABLE to reclaim unused space and defragment storage. Causes an implicit commit and cannot run inside an active transaction."
            }
            Self::Vacuum => {
                "Reclaims storage space. VACUUM cannot run inside a transaction block and may require table ownership or elevated privileges."
            }
            Self::VacuumAnalyze if is_mysql => {
                "Runs OPTIMIZE TABLE followed by ANALYZE TABLE. Causes an implicit commit and cannot run inside an active transaction."
            }
            Self::VacuumAnalyze => {
                "Reclaims storage space and updates planner statistics. Cannot run inside a transaction block."
            }
            Self::Reindex if is_postgres => {
                "Rebuilds indexes. Acquires heavy locks unless CONCURRENTLY is enabled (REINDEX DATABASE and CONCURRENTLY cannot run inside a transaction block)."
            }
            Self::Reindex if is_mysql => {
                "Runs OPTIMIZE TABLE to rebuild table and index storage. Causes an implicit commit and cannot run inside an active transaction."
            }
            Self::Reindex => "Rebuilds SQLite indexes. Acquires an exclusive write lock.",
        }
    }

    pub(super) fn allows_table_target(self, driver_id: &str) -> bool {
        match self {
            Self::Vacuum => driver_id == "postgres" || driver_id == "mysql",
            Self::Analyze | Self::VacuumAnalyze | Self::Reindex => true,
        }
    }
}

pub(super) fn show_error_alert(window: &ApplicationWindow, title: &str, detail: &str) {
    AlertDialog::builder()
        .modal(true)
        .message(title)
        .detail(detail)
        .buttons(["OK"])
        .default_button(0)
        .cancel_button(0)
        .build()
        .show(Some(window));
}

fn format_tx_guard_error(op: &MaintenanceOperation) -> Option<&'static str> {
    match op {
        MaintenanceOperation::Vacuum { .. } => {
            Some("VACUUM cannot run inside an active transaction block. Commit or roll back first.")
        }
        MaintenanceOperation::VacuumAnalyze { .. } => Some(
            "VACUUM (ANALYZE) cannot run inside an active transaction block. Commit or roll back first.",
        ),
        MaintenanceOperation::Reindex {
            target: None,
            concurrently: false,
        } => Some(
            "REINDEX DATABASE cannot run inside an active transaction block. Commit or roll back first.",
        ),
        MaintenanceOperation::Reindex {
            concurrently: true, ..
        } => Some(
            "REINDEX CONCURRENTLY cannot run inside an active transaction block. Commit or roll back first.",
        ),
        MaintenanceOperation::RefreshMaterializedView {
            concurrently: true, ..
        } => Some(
            "REFRESH MATERIALIZED VIEW CONCURRENTLY cannot run inside an active transaction block. Commit or roll back first.",
        ),
        _ => None,
    }
}

pub(super) fn execute_maintenance_op(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    op_label: &str,
    op: MaintenanceOperation,
) {
    if state.busy.get() {
        return;
    }

    let session_borrow = state.session.borrow();
    let Some(session) = session_borrow.as_ref() else {
        status.set_text("Connect to a database first");
        return;
    };

    let is_postgres = session.driver_id() == "postgres";
    let is_mysql = session.driver_id() == "mysql";
    if session.in_transaction()
        && let Some(msg) = format_tx_guard_error(&op)
        && (is_postgres
            || is_mysql
            || matches!(
                op,
                MaintenanceOperation::Vacuum { .. } | MaintenanceOperation::VacuumAnalyze { .. }
            ))
    {
        status.set_text(msg);
        results_panel.show_message(msg);
        show_error_alert(window, "Active Transaction", msg);
        return;
    }

    state.busy.set(true);
    let caps = Some(session.capabilities());
    sync_execution_actions(window, caps, true, state.has_tabs.get());
    status.set_text(&format!("Running {op_label}…"));

    let win_done = window.clone();
    let state_done = state.clone();
    let status_done = status.clone();
    let results_done = results_panel.clone();
    let title = op_label.to_string();

    session.run_maintenance(op, move |result| {
        state_done.busy.set(false);
        let caps = state_done
            .session
            .borrow()
            .as_ref()
            .map(|s| s.capabilities());
        sync_execution_actions(&win_done, caps, false, state_done.has_tabs.get());

        match result {
            Ok(report) => {
                let dur = format_duration_ms(report.duration_ms);
                let msg = format!("Completed {} ({dur})", report.sql_executed);
                status_done.set_text(&msg);
                results_done.show_message(&msg);
            }
            Err(error) => {
                let msg = format!("{title} failed: {error}");
                status_done.set_text(&msg);
                results_done.show_message(&msg);
                show_error_alert(&win_done, &format!("{title} Failed"), &error.to_string());
            }
        }
    });
}
