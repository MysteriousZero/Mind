use gtk::gio;
use gtk::prelude::*;
use gtk::{
    AlertDialog, ApplicationWindow, Box as GtkBox, Button, CheckButton, DropDown, Label,
    Orientation, StringList, Window,
};

use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::format_duration_ms;
use crate::app::state::AppState;
use crate::db::backend::{InspectionReportKind, MaintenanceOperation};
use crate::db::schema::SchemaObjectType;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;

#[derive(Clone, Copy)]
enum TargetMaintenanceKind {
    Analyze,
    Vacuum,
    VacuumAnalyze,
    Reindex,
}

impl TargetMaintenanceKind {
    fn title(self) -> &'static str {
        match self {
            Self::Analyze => "Analyze Table / Database",
            Self::Vacuum => "Vacuum Database",
            Self::VacuumAnalyze => "Vacuum and Analyze",
            Self::Reindex => "Reindex Table / Database",
        }
    }

    fn action_label(self) -> &'static str {
        match self {
            Self::Analyze => "Run ANALYZE",
            Self::Vacuum => "Run VACUUM",
            Self::VacuumAnalyze => "Run VACUUM (ANALYZE)",
            Self::Reindex => "Run REINDEX",
        }
    }

    fn guidance(self, driver_id: &str) -> &'static str {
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

    fn allows_table_target(self, driver_id: &str) -> bool {
        match self {
            Self::Vacuum => driver_id == "postgres" || driver_id == "mysql",
            Self::Analyze | Self::VacuumAnalyze | Self::Reindex => true,
        }
    }
}

fn show_error_alert(window: &ApplicationWindow, title: &str, detail: &str) {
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

fn execute_maintenance_op(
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

fn show_target_maintenance_dialog(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
    kind: TargetMaintenanceKind,
) {
    let driver_id = state
        .session
        .borrow()
        .as_ref()
        .map(|s| s.driver_id())
        .unwrap_or("sqlite");
    let is_postgres = driver_id == "postgres";

    let dialog = Window::builder()
        .title(kind.title())
        .transient_for(window)
        .modal(true)
        .resizable(false)
        .default_width(420)
        .build();

    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let info_label = Label::new(Some(kind.guidance(driver_id)));
    info_label.set_xalign(0.0);
    info_label.set_wrap(true);
    info_label.add_css_class("dim-label");
    content.append(&info_label);

    let mut targets = vec!["Entire Database".to_string()];
    if kind.allows_table_target(driver_id)
        && let Some(snapshot) = schema_panel.current_schema()
    {
        for tbl in snapshot.tables {
            targets.push(tbl.name);
        }
    }

    let target_label = Label::new(Some("Target"));
    target_label.set_xalign(0.0);
    let target_refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let target_dropdown = DropDown::from_strings(&target_refs);
    target_dropdown.set_selected(0);
    target_dropdown.set_sensitive(targets.len() > 1);

    content.append(&target_label);
    content.append(&target_dropdown);

    let concurrently_check = CheckButton::with_label(
        "CONCURRENTLY (reduce locks; cannot run inside a transaction block)",
    );
    if matches!(kind, TargetMaintenanceKind::Reindex) && is_postgres {
        content.append(&concurrently_check);
    }

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    let cancel_btn = Button::with_label("Cancel");
    let run_btn = Button::with_label(kind.action_label());
    run_btn.add_css_class("suggested-action");

    actions.append(&cancel_btn);
    actions.append(&run_btn);
    content.append(&actions);
    dialog.set_child(Some(&content));

    let dialog_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dialog_cancel.close();
    });

    let dialog_run = dialog.clone();
    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();
    run_btn.connect_clicked(move |_| {
        let selected_idx = target_dropdown.selected();
        let target = if selected_idx == 0 || selected_idx == gtk::INVALID_LIST_POSITION {
            None
        } else {
            targets.get(selected_idx as usize).cloned()
        };
        let concurrently = concurrently_check.is_active();
        let op = match kind {
            TargetMaintenanceKind::Analyze => MaintenanceOperation::Analyze { target },
            TargetMaintenanceKind::Vacuum => MaintenanceOperation::Vacuum { target },
            TargetMaintenanceKind::VacuumAnalyze => MaintenanceOperation::VacuumAnalyze { target },
            TargetMaintenanceKind::Reindex => MaintenanceOperation::Reindex {
                target,
                concurrently,
            },
        };
        dialog_run.close();
        execute_maintenance_op(&win, &state, &status, &results, kind.title(), op);
    });

    dialog.present();
}

fn show_refresh_matview_dialog(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    let matviews: Vec<String> = schema_panel
        .current_schema()
        .map(|s| {
            s.objects
                .into_iter()
                .filter(|o| o.object_type == SchemaObjectType::MaterializedView)
                .map(|o| o.name)
                .collect()
        })
        .unwrap_or_default();

    if matviews.is_empty() {
        let msg = "No materialized views found in the connected database.";
        status.set_text(msg);
        show_error_alert(window, "Refresh Materialized View", msg);
        return;
    }

    let dialog = Window::builder()
        .title("Refresh Materialized View")
        .transient_for(window)
        .modal(true)
        .resizable(false)
        .default_width(420)
        .build();

    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let info_label = Label::new(Some(
        "Replaces materialized view contents. Without CONCURRENTLY, readers are blocked while refreshing; CONCURRENTLY requires a unique index and cannot run inside a transaction.",
    ));
    info_label.set_xalign(0.0);
    info_label.set_wrap(true);
    info_label.add_css_class("dim-label");
    content.append(&info_label);

    let view_label = Label::new(Some("Materialized View"));
    view_label.set_xalign(0.0);
    let view_refs: Vec<&str> = matviews.iter().map(String::as_str).collect();
    let view_dropdown = DropDown::new(Some(StringList::new(&view_refs)), gtk::Expression::NONE);
    view_dropdown.set_selected(0);

    let concurrently_check = CheckButton::with_label(
        "CONCURRENTLY (requires a unique index; cannot run inside a transaction block)",
    );

    content.append(&view_label);
    content.append(&view_dropdown);
    content.append(&concurrently_check);

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    let cancel_btn = Button::with_label("Cancel");
    let run_btn = Button::with_label("Refresh View");
    run_btn.add_css_class("suggested-action");
    actions.append(&cancel_btn);
    actions.append(&run_btn);
    content.append(&actions);
    dialog.set_child(Some(&content));

    let dialog_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dialog_cancel.close();
    });

    let dialog_run = dialog.clone();
    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();
    run_btn.connect_clicked(move |_| {
        let idx = view_dropdown.selected();
        let Some(view_name) = matviews.get(idx as usize).cloned() else {
            return;
        };
        let op = MaintenanceOperation::RefreshMaterializedView {
            view_name,
            concurrently: concurrently_check.is_active(),
        };
        dialog_run.close();
        execute_maintenance_op(
            &win,
            &state,
            &status,
            &results,
            "Refresh Materialized View",
            op,
        );
    });

    dialog.present();
}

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
