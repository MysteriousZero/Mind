pub mod backup;
mod backup_helpers;
mod backup_restore;
pub mod browse;
pub mod browse_mutations;
pub mod connection_ops;
pub mod csv_import;
pub mod database;
mod database_actions;
mod database_dialogs;
pub mod diagnostics;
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

use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Button, Label, MenuButton};
use std::cell::Cell;
use std::rc::Rc;

use crate::app::actions::database::sync_execution_actions;
use crate::app::state::AppState;
use crate::db::schema::SchemaObjectType;
use crate::services::sql::definition::DefinitionTarget;
use crate::ui::components::status_bar::TransactionControls;
use crate::ui::dialogs::export_dialog::{ExportFormat, show_export_dialog};
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;

fn schema_tree_path(
    snapshot: Option<&crate::db::schema::SchemaSnapshot>,
    qualified: &str,
    group: &str,
    tail: &[&str],
) -> Vec<String> {
    let is_schema_grouped = snapshot.is_some_and(|s| !s.schemas.is_empty());
    let (mut path, leaf) = if is_schema_grouped {
        let (schema_name, raw_name) =
            crate::db::schema::SchemaSnapshot::split_qualified_name(qualified);
        (
            vec![
                "Database".to_string(),
                "Schemas".to_string(),
                schema_name.to_string(),
            ],
            raw_name.to_string(),
        )
    } else {
        (vec!["Database".to_string()], qualified.to_string())
    };
    path.push(group.to_string());
    path.push(leaf);
    for segment in tail {
        path.push((*segment).to_string());
    }
    path
}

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

    // Go to Definition (F12, Ctrl+Click, Query menu).
    {
        let go_to_def_action = gio::SimpleAction::new("go-to-definition", None);
        let editor_for_action = editor_panel.clone();
        go_to_def_action.connect_activate(move |_, _| {
            editor_for_action.trigger_go_to_definition();
        });
        window.add_action(&go_to_def_action);

        let schema_for_def = schema_panel.clone();
        let status_for_def = status.clone();
        editor_panel.set_on_go_to_definition(move |maybe_target| {
            let Some(target) = maybe_target else {
                status_for_def.set_text("No SQL definition found at cursor");
                return;
            };

            let current_snapshot = schema_for_def.current_schema();
            let is_schema_grouped = current_snapshot
                .as_ref()
                .is_some_and(|s| !s.schemas.is_empty());
            let build_path = |qualified: &str, group: &str, tail: &[&str]| {
                schema_tree_path(current_snapshot.as_ref(), qualified, group, tail)
            };

            match target {
                DefinitionTarget::Cte { name, .. } => {
                    status_for_def.set_text(&format!("Jumped to CTE {name}"));
                }
                DefinitionTarget::Table { table_name } => {
                    let path = build_path(&table_name, "Tables", &[]);
                    if schema_for_def.navigate_to_path(&path) {
                        status_for_def.set_text(&format!("Navigated to table {table_name}"));
                    } else {
                        status_for_def
                            .set_text(&format!("Table {table_name} not found in schema browser"));
                    }
                }
                DefinitionTarget::Column {
                    table_name,
                    column_name,
                } => {
                    let col_path = build_path(&table_name, "Tables", &["Columns", &column_name]);
                    let view_path = build_path(&table_name, "Views", &[]);
                    if schema_for_def.navigate_to_path(&col_path) {
                        status_for_def
                            .set_text(&format!("Navigated to {table_name}.{column_name}"));
                    } else if schema_for_def.navigate_to_path(&view_path) {
                        status_for_def.set_text(&format!("Navigated to view {table_name}"));
                    } else {
                        status_for_def.set_text(&format!(
                            "Column {table_name}.{column_name} not found in schema browser"
                        ));
                    }
                }
                DefinitionTarget::Object {
                    object_type,
                    name,
                    table_name,
                } => {
                    let navigated = match object_type {
                        SchemaObjectType::Table => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Tables", &[]))
                        }
                        SchemaObjectType::ForeignTable => schema_for_def
                            .navigate_to_path(&build_path(&name, "Foreign Tables", &[])),
                        SchemaObjectType::View => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Views", &[]))
                        }
                        SchemaObjectType::MaterializedView => schema_for_def
                            .navigate_to_path(&build_path(&name, "Materialized Views", &[])),
                        SchemaObjectType::Function => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Functions", &[]))
                        }
                        SchemaObjectType::Procedure => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Procedures", &[]))
                        }
                        SchemaObjectType::Sequence => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Sequences", &[]))
                        }
                        SchemaObjectType::Index => {
                            let (_, idx_leaf) = if is_schema_grouped {
                                crate::db::schema::SchemaSnapshot::split_qualified_name(&name)
                            } else {
                                ("", name.as_str())
                            };
                            table_name.as_ref().is_some_and(|tbl| {
                                schema_for_def.navigate_to_path(&build_path(
                                    tbl,
                                    "Tables",
                                    &["Indexes", idx_leaf],
                                ))
                            })
                        }
                        SchemaObjectType::Trigger => {
                            let (_, trg_leaf) = if is_schema_grouped {
                                crate::db::schema::SchemaSnapshot::split_qualified_name(&name)
                            } else {
                                ("", name.as_str())
                            };
                            table_name.as_ref().is_some_and(|tbl| {
                                schema_for_def.navigate_to_path(&build_path(
                                    tbl,
                                    "Tables",
                                    &["Triggers", trg_leaf],
                                )) || schema_for_def.navigate_to_path(&build_path(
                                    tbl,
                                    "Views",
                                    &[trg_leaf],
                                ))
                            })
                        }
                        SchemaObjectType::Type => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Enums", &[]))
                                || schema_for_def.navigate_to_path(&build_path(&name, "Types", &[]))
                        }
                    };
                    if navigated {
                        status_for_def.set_text(&format!("Navigated to {name}"));
                    } else {
                        status_for_def.set_text(&format!("{name} not found in schema browser"));
                    }
                }
            }
        });
    }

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
