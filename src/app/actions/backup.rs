use super::backup_helpers::{
    backup_dialog_title, default_backup_extension, file_filter_for_driver, show_alert,
};
pub use super::backup_helpers::{format_byte_size, suggested_backup_filename_for_driver};
use super::backup_restore::install_restore_action;
use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::format_duration_ms;
use crate::app::actions::transaction::confirm_if_in_transaction;
use crate::app::state::AppState;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, FileDialog, Label};

fn install_backup_action(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
) {
    let action = gio::SimpleAction::new("db-backup", None);
    action.set_enabled(false);

    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();

    action.connect_activate(move |_, _| {
        if state.busy.get() || state.session.borrow().is_none() {
            if state.session.borrow().is_none() {
                status.set_text("Connect to a database first");
            }
            return;
        }

        let win_open = win.clone();
        let state_open = state.clone();
        let status_open = status.clone();
        let results_open = results.clone();

        confirm_if_in_transaction(&win, &state, &status, move || {
            let driver_id = state_open
                .session
                .borrow()
                .as_ref()
                .map(|s| s.driver_id().to_string())
                .unwrap_or_else(|| "sqlite".to_string());
            let dialog = FileDialog::new();
            dialog.set_title(backup_dialog_title(&driver_id));
            dialog.set_accept_label(Some("Backup"));
            dialog.set_modal(true);

            let (filters, filter) = file_filter_for_driver(&driver_id);
            dialog.set_filters(Some(&filters));
            dialog.set_default_filter(Some(&filter));
            let suggested = suggested_backup_filename_for_driver(
                &driver_id,
                state_open.connection_key.borrow().as_deref(),
            );
            dialog.set_initial_name(Some(&suggested));

            let win_save = win_open.clone();
            let state_save = state_open.clone();
            let status_save = status_open.clone();
            let results_save = results_open.clone();

            dialog.save(Some(&win_open), None::<&gio::Cancellable>, move |choice| {
                let file = match choice {
                    Ok(file) => file,
                    Err(error) if crate::ui::dialogs::is_dialog_cancelled(&error) => {
                        status_save.set_text("Backup cancelled");
                        return;
                    }
                    Err(error) => {
                        let msg = format!("Could not open backup dialog: {error}");
                        status_save.set_text(&msg);
                        show_alert(&win_save, "Backup Failed", &msg);
                        return;
                    }
                };

                let Some(mut dest_path) = file.path() else {
                    status_save.set_text("Selected backup location is not a local file.");
                    return;
                };
                if dest_path.extension().is_none() {
                    dest_path.set_extension(default_backup_extension(&driver_id));
                }

                if state_save.busy.get() {
                    return;
                }
                let session_borrow = state_save.session.borrow();
                let Some(session) = session_borrow.as_ref() else {
                    status_save.set_text("Connect to a database first");
                    return;
                };

                state_save.busy.set(true);
                sync_execution_actions(
                    &win_save,
                    state_save.capabilities(),
                    true,
                    state_save.has_tabs.get(),
                );
                status_save.set_text("Backing up database…");

                let win_done = win_save.clone();
                let state_done = state_save.clone();
                let status_done = status_save.clone();
                let results_done = results_save.clone();

                session.backup_database(dest_path, move |outcome| {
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
                            let size = format_byte_size(report.bytes);
                            let name = report
                                .destination
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("backup");
                            status_done.set_text(&format!("Backup saved to {name} ({size}, {dur})"));
                            results_done.show_message(&format!(
                                "Database backed up successfully in {dur}.\nDestination: {}\nSize: {size} ({} bytes)",
                                report.destination.display(),
                                report.bytes
                            ));
                            show_alert(
                                &win_done,
                                "Backup Complete",
                                &format!(
                                    "Saved backup to {} ({size}, {dur}).",
                                    report.destination.display()
                                ),
                            );
                        }
                        Err(error) => {
                            let msg = format!("Backup failed: {error}");
                            status_done.set_text(&msg);
                            results_done.show_message(&msg);
                            show_alert(&win_done, "Backup Failed", &error.to_string());
                        }
                    }
                });
            });
        });
    });

    window.add_action(&action);
}

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    install_backup_action(window, state, status, results_panel);
    install_restore_action(
        window,
        state,
        status,
        editor_panel,
        results_panel,
        schema_panel,
    );
}
