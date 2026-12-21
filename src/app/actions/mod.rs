pub mod backup;
mod backup_helpers;
mod backup_restore;
pub mod browse;
mod browse_loader;
pub mod browse_mutations;
mod connection_activate;
pub mod connection_ops;
pub mod csv_import;
pub mod database;
mod database_actions;
mod database_dialogs;
pub mod diagnostics;
mod diagnostics_actions;
mod go_to_definition;
use go_to_definition::schema_tree_path;
pub mod help;
pub mod maintenance;
mod maintenance_dialogs;
mod maintenance_ops;
pub mod query;
pub mod query_feedback;
pub mod query_params;
pub mod session_recovery;
pub mod transaction;
pub mod view;
mod view_zoom;

use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Button, Label, MenuButton};
use std::cell::Cell;
use std::rc::Rc;

use crate::app::actions::database::sync_execution_actions;
use crate::app::state::AppState;
use crate::ui::components::status_bar::TransactionControls;
use crate::ui::dialogs::export_dialog::{ExportFormat, show_export_dialog};
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;

pub struct InstallActionsContext<'a> {
    pub window: &'a ApplicationWindow,
    pub state: &'a AppState,
    pub tx_controls: &'a TransactionControls,
    pub connection_label: &'a Label,
    pub connection_button: &'a MenuButton,
    pub status: &'a Label,
    pub editor_panel: &'a EditorPanel,
    pub results_panel: &'a ResultsPanel,
    pub schema_panel: &'a SchemaBrowserPanel,
    pub schema_button: &'a Button,
    pub results_button: &'a Button,
    pub theme_button: &'a Button,
    pub view_menu: Option<&'a crate::ui::components::view_menu::ViewMenuPanel>,
}

pub fn install_all(ctx: InstallActionsContext<'_>) {
    let window = ctx.window;
    let state = ctx.state;
    let status = ctx.status;
    let editor_panel = ctx.editor_panel;
    let results_panel = ctx.results_panel;
    let schema_panel = ctx.schema_panel;

    editor_panel.apply_preferences(&state.preferences.borrow());
    database::install(&ctx);
    query::install(
        window,
        state,
        status,
        editor_panel,
        results_panel,
        schema_panel,
    );
    session_recovery::install(window, state, status, editor_panel, results_panel);
    diagnostics::install(window, state, status, results_panel);
    maintenance::install(window, state, status, results_panel, schema_panel);
    backup::install(
        window,
        state,
        status,
        editor_panel,
        results_panel,
        schema_panel,
    );
    csv_import::install(
        window,
        state,
        status,
        editor_panel,
        results_panel,
        schema_panel,
    );
    transaction::install(window, state, status, editor_panel, schema_panel);
    browse::install(window, state, status, results_panel, schema_panel);
    view::install(&ctx);
    help::install(window, state);

    let win = window.clone();
    let session = state.session.clone();
    let busy = state.busy.clone();
    let has_tabs = state.has_tabs.clone();
    editor_panel.set_on_tabs_changed(move |tabs_present| {
        has_tabs.set(tabs_present);
        let caps = session.borrow().as_ref().map(|s| s.capabilities());
        sync_execution_actions(&win, caps, busy.get(), tabs_present);
    });

    // Debounced SQLite prepare diagnostics on open editor tabs.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let editor_for_diag = editor_panel.clone();

        editor_panel.set_on_validate_buffer(
            move |buffer, revision, statements, pending_objects| {
                if busy.get() {
                    return;
                }
                let session_borrow = session.borrow();
                let Some(active_session) = session_borrow.as_ref() else {
                    return;
                };

                let editor_done = editor_for_diag.clone();
                active_session.validate_statements(statements, move |issues| {
                    editor_done.apply_buffer_sqlite_issues(
                        &buffer,
                        revision,
                        issues,
                        &pending_objects,
                    );
                });
            },
        );
    }

    // Show diagnostic under cursor in the status bar without clobbering query results.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let status = status.clone();
        let showing_diagnostic = Rc::new(Cell::new(false));

        editor_panel.set_on_cursor_diagnostic(move |maybe_diag| {
            if busy.get() {
                return;
            }
            match maybe_diag {
                Some(diag) => {
                    showing_diagnostic.set(true);
                    status.set_text(&format!(
                        "Ln {}, Col {}: {}",
                        diag.line, diag.column, diag.message
                    ));
                }
                None if showing_diagnostic.replace(false) => {
                    if let Some(active) = session.borrow().as_ref() {
                        let label = match active.driver_id() {
                            "postgres" => "PostgreSQL database connected",
                            "mysql" => "MySQL database connected",
                            "mongodb" => "MongoDB database connected",
                            _ => "SQLite database connected",
                        };
                        status.set_text(label);
                    } else {
                        status.set_text("No database connected");
                    }
                }
                None => {}
            }
        });
    }

    go_to_definition::install_go_to_definition_action(window, editor_panel, schema_panel, status);

    // Schema Diagram (ERD) workspace tab & table navigation.
    {
        let show_erd_action = gio::SimpleAction::new("show-erd", None);
        show_erd_action.set_enabled(false);
        let editor_for_erd = editor_panel.clone();
        let session_for_erd = state.session.clone();
        let status_for_erd = status.clone();
        show_erd_action.connect_activate(move |_, _| {
            if session_for_erd.borrow().is_none() {
                status_for_erd.set_text("Connect to a database first");
                return;
            }
            editor_for_erd.open_erd_tab();
        });
        window.add_action(&show_erd_action);

        let status_for_select = status.clone();
        editor_panel.set_on_erd_select_table(move |maybe_table| {
            if let Some(table) = maybe_table {
                status_for_select.set_text(&format!(
                    "Table {table} (double-click to inspect in Database Explorer)"
                ));
            }
        });

        let schema_for_erd = schema_panel.clone();
        let status_for_open = status.clone();
        editor_panel.set_on_erd_open_table(move |table_name| {
            let snapshot = schema_for_erd.current_schema();
            let path = schema_tree_path(snapshot.as_ref(), table_name, "Tables", &[]);
            if schema_for_erd.navigate_to_path(&path) {
                status_for_open.set_text(&format!("Navigated to table {table_name}"));
            }
        });
    }

    // Export current Data results as CSV or JSON.
    {
        let win_for_export = window.clone();
        let results_for_export = results_panel.clone();
        let status_for_export = status.clone();
        results_panel.set_on_export(move |format| {
            let Some((table_name, result)) = results_for_export.active_export_data() else {
                status_for_export.set_text("No query results available to export");
                return;
            };
            let stem = table_name.as_deref().unwrap_or("query_results");
            show_export_dialog(&win_for_export, stem, format, result, &status_for_export);
        });
    }

    for (action_name, format) in [
        ("export-csv", ExportFormat::Csv),
        ("export-json", ExportFormat::Json),
    ] {
        let export_action = gio::SimpleAction::new(action_name, None);
        let win_for_export = window.clone();
        let results_for_export = results_panel.clone();
        let status_for_export = status.clone();

        export_action.connect_activate(move |_, _| {
            let Some((table_name, result)) = results_for_export.active_export_data() else {
                status_for_export.set_text("No query results available to export");
                return;
            };
            let stem = table_name.as_deref().unwrap_or("query_results");
            show_export_dialog(&win_for_export, stem, format, result, &status_for_export);
        });
        window.add_action(&export_action);
    }
}
