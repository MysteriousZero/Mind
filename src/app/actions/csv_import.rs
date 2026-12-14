use gtk::gio;
use gtk::prelude::*;
use gtk::{AlertDialog, ApplicationWindow, FileDialog, FileFilter, Label};
use std::fs;

use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::format_duration_ms;
use crate::app::state::AppState;
use crate::ui::dialogs::csv_import_dialog::show_csv_import_dialog;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;

fn show_alert(window: &ApplicationWindow, title: &str, detail: &str) {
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

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    let action = gio::SimpleAction::new("db-import-csv", None);
    action.set_enabled(false);

    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let editor = editor_panel.clone();
    let results = results_panel.clone();
    let schema = schema_panel.clone();

    action.connect_activate(move |_, _| {
        if state.busy.get() {
            return;
        }
        if state.session.borrow().is_none() {
            status.set_text("Connect to a database first");
            return;
        }

        let dialog = FileDialog::new();
        dialog.set_title("Import CSV File");
        dialog.set_accept_label(Some("Open"));
        dialog.set_modal(true);

        let filter = FileFilter::new();
        filter.set_name(Some("Delimited text files (*.csv, *.tsv, *.txt)"));
        filter.add_pattern("*.csv");
        filter.add_pattern("*.tsv");
        filter.add_pattern("*.txt");

        let filters = gio::ListStore::new::<FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&filter));

        let win_open = win.clone();
        let state_open = state.clone();
        let status_open = status.clone();
        let editor_open = editor.clone();
        let results_open = results.clone();
        let schema_open = schema.clone();

        dialog.open(Some(&win), None::<&gio::Cancellable>, move |choice| {
            let file = match choice {
                Ok(file) => file,
                Err(error) if crate::ui::dialogs::is_dialog_cancelled(&error) => {
                    status_open.set_text("CSV import cancelled");
                    return;
                }
                Err(error) => {
                    let msg = format!("Could not open CSV chooser: {error}");
                    status_open.set_text(&msg);
                    show_alert(&win_open, "CSV Import Failed", &msg);
                    return;
                }
            };

            let Some(path) = file.path() else {
                status_open.set_text("Selected CSV location is not a local file.");
                return;
            };

            let raw_csv = match fs::read_to_string(&path) {
                Ok(content) => content,
                Err(error) => {
                    let msg = format!("Failed to read {}: {error}", path.display());
                    status_open.set_text(&msg);
                    show_alert(&win_open, "CSV Import Failed", &msg);
                    return;
                }
            };

            let current_schema = schema_open.current_schema();
            let win_run = win_open.clone();
            let state_run = state_open.clone();
            let status_run = status_open.clone();
            let editor_run = editor_open.clone();
            let results_run = results_open.clone();
            let schema_run = schema_open.clone();

            show_csv_import_dialog(&win_open, path, raw_csv, current_schema, move |request| {
                if state_run.busy.get() {
                    return;
                }
                let session_borrow = state_run.session.borrow();
                let Some(session) = session_borrow.as_ref() else {
                    status_run.set_text("Connect to a database first");
                    return;
                };

                let table_name = request.table_name.clone();
                state_run.busy.set(true);
                sync_execution_actions(
                    &win_run,
                    state_run.capabilities(),
                    true,
                    state_run.has_tabs.get(),
                );
                status_run.set_text(&format!("Importing CSV into \"{table_name}\"…"));

                let win_done = win_run.clone();
                let state_done = state_run.clone();
                let status_done = status_run.clone();
                let editor_done = editor_run.clone();
                let results_done = results_run.clone();
                let schema_done = schema_run.clone();

                session.import_csv(request, move |outcome| {
                    state_done.busy.set(false);
                    sync_execution_actions(
                        &win_done,
                        state_done.capabilities(),
                        false,
                        state_done.has_tabs.get(),
                    );

                    match outcome {
                        Ok(report) => {
                            let dur = format_duration_ms(report.duration_ms);
                            if let Ok(snapshot) = report.schema {
                                schema_done.refresh(&snapshot);
                                editor_done.set_schema(Some(&snapshot));
                                editor_done.revalidate_all_tabs();
                            }

                            let action_desc = if report.created_table {
                                "Created table and imported"
                            } else {
                                "Appended"
                            };
                            status_done.set_text(&format!(
                                "Imported {} row(s) into \"{}\" ({dur})",
                                report.rows_imported, report.table_name
                            ));
                            results_done.show_message(&format!(
                                "{action_desc} {} row(s) into \"{}\" in {dur}.",
                                report.rows_imported, report.table_name
                            ));
                            show_alert(
                                &win_done,
                                "CSV Import Complete",
                                &format!(
                                    "{action_desc} {} row(s) into \"{}\" ({dur}).",
                                    report.rows_imported, report.table_name
                                ),
                            );
                        }
                        Err(error) => {
                            let msg = format!("CSV import failed: {error}");
                            status_done.set_text(&msg);
                            results_done.show_message(&msg);
                            show_alert(&win_done, "CSV Import Failed", &error.to_string());
                        }
                    }
                });
            });
        });
    });

    window.add_action(&action);
}
