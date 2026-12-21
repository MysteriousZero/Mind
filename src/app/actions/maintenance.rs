use super::maintenance_dialogs::{show_refresh_matview_dialog, show_target_maintenance_dialog};
use super::maintenance_ops::{TargetMaintenanceKind, show_error_alert};
use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::format_duration_ms;
use crate::app::state::AppState;
use crate::db::backend::InspectionReportKind;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};

fn install_target_maintenance_action(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
    action_name: &str,
    kind: TargetMaintenanceKind,
) {
    let action = gio::SimpleAction::new(action_name, None);
    action.set_enabled(false);

    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();
    let schema = schema_panel.clone();
    action.connect_activate(move |_, _| {
        if state.busy.get() || state.session.borrow().is_none() {
            return;
        }
        show_target_maintenance_dialog(&win, &state, &status, &results, &schema, kind);
    });

    window.add_action(&action);
}

fn install_inspection_action(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    action_name: &str,
    title: &'static str,
    kind: InspectionReportKind,
) {
    let action = gio::SimpleAction::new(action_name, None);
    action.set_enabled(false);

    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();

    action.connect_activate(move |_, _| {
        if state.busy.get() {
            return;
        }
        let session_borrow = state.session.borrow();
        let Some(session) = session_borrow.as_ref() else {
            status.set_text("Connect to a database first");
            return;
        };

        state.busy.set(true);
        let caps = Some(session.capabilities());
        sync_execution_actions(&win, caps, true, state.has_tabs.get());
        status.set_text(&format!("Running {title}…"));

        let win_done = win.clone();
        let state_done = state.clone();
        let status_done = status.clone();
        let results_done = results.clone();

        session.inspect_stats(kind, move |outcome| {
            state_done.busy.set(false);
            let caps = state_done
                .session
                .borrow()
                .as_ref()
                .map(|s| s.capabilities());
            sync_execution_actions(&win_done, caps, false, state_done.has_tabs.get());

            match outcome {
                Ok(report) => {
                    let dur = format_duration_ms(report.duration_ms);
                    let msg = format!("{} ({dur})", report.summary);
                    status_done.set_text(&msg);
                    results_done.show_query_result(&report.result, &msg);
                }
                Err(error) => {
                    let msg = format!("{title} failed: {error}");
                    status_done.set_text(&msg);
                    results_done.show_message(&msg);
                    show_error_alert(&win_done, &format!("{title} Failed"), &error.to_string());
                }
            }
        });
    });

    window.add_action(&action);
}

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    install_target_maintenance_action(
        window,
        state,
        status,
        results_panel,
        schema_panel,
        "db-analyze",
        TargetMaintenanceKind::Analyze,
    );
    install_target_maintenance_action(
        window,
        state,
        status,
        results_panel,
        schema_panel,
        "db-vacuum",
        TargetMaintenanceKind::Vacuum,
    );
    install_target_maintenance_action(
        window,
        state,
        status,
        results_panel,
        schema_panel,
        "db-vacuum-analyze",
        TargetMaintenanceKind::VacuumAnalyze,
    );
    install_target_maintenance_action(
        window,
        state,
        status,
        results_panel,
        schema_panel,
        "db-reindex",
        TargetMaintenanceKind::Reindex,
    );

    {
        let refresh_action = gio::SimpleAction::new("db-refresh-matview", None);
        refresh_action.set_enabled(false);
        let win = window.clone();
        let state = state.clone();
        let status = status.clone();
        let results = results_panel.clone();
        let schema = schema_panel.clone();
        refresh_action.connect_activate(move |_, _| {
            if state.busy.get() || state.session.borrow().is_none() {
                return;
            }
            show_refresh_matview_dialog(&win, &state, &status, &results, &schema);
        });
        window.add_action(&refresh_action);
    }

    let inspection_actions = [
        (
            "db-inspect-size",
            "Database Size",
            InspectionReportKind::DatabaseSize,
        ),
        (
            "db-inspect-relations",
            "Table & Index Sizes",
            InspectionReportKind::TableAndIndexSizes,
        ),
        (
            "db-inspect-activity",
            "Active Connections & Queries",
            InspectionReportKind::ActivityMonitor,
        ),
        (
            "db-inspect-idle-tx",
            "Idle-in-Transaction Sessions",
            InspectionReportKind::IdleInTransaction,
        ),
        (
            "db-inspect-locks",
            "Locks & Blocking Queries",
            InspectionReportKind::LockAndBlocking,
        ),
        (
            "db-inspect-table-scans",
            "Table Scan Statistics",
            InspectionReportKind::TableScanStats,
        ),
        (
            "db-inspect-index-usage",
            "Index Usage Statistics",
            InspectionReportKind::IndexUsage,
        ),
        (
            "db-inspect-unused-indexes",
            "Unused Indexes",
            InspectionReportKind::UnusedIndexes,
        ),
    ];

    for (action_name, title, kind) in inspection_actions {
        install_inspection_action(
            window,
            state,
            status,
            results_panel,
            action_name,
            title,
            kind,
        );
    }
}
