use super::backup_helpers::{
    active_db_display_name, file_filter_for_driver, restore_confirmation_copy,
    restore_dialog_title, show_alert,
};
use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::format_duration_ms;
use crate::app::actions::transaction::confirm_if_in_transaction;
use crate::app::state::AppState;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
use gtk::gio;
use gtk::prelude::*;
use gtk::{AlertDialog, ApplicationWindow, FileDialog, Label};

pub(super) fn install_restore_action(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    let action = gio::SimpleAction::new("db-restore", None);
    action.set_enabled(false);

    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let editor = editor_panel.clone();
    let results = results_panel.clone();
    let schema = schema_panel.clone();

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
        let editor_open = editor.clone();
        let results_open = results.clone();
        let schema_open = schema.clone();

        confirm_if_in_transaction(&win, &state, &status, move || {
            let driver_id = state_open
                .session
                .borrow()
                .as_ref()
                .map(|s| s.driver_id().to_string())
                .unwrap_or_else(|| "sqlite".to_string());
            let dialog = FileDialog::new();
            dialog.set_title(restore_dialog_title(&driver_id));
            dialog.set_accept_label(Some("Choose Backup"));
            dialog.set_modal(true);

            let (filters, filter) = file_filter_for_driver(&driver_id);
            dialog.set_filters(Some(&filters));
            dialog.set_default_filter(Some(&filter));

            let win_pick = win_open.clone();
            let state_pick = state_open.clone();
            let status_pick = status_open.clone();
            let editor_pick = editor_open.clone();
            let results_pick = results_open.clone();
            let schema_pick = schema_open.clone();

            dialog.open(Some(&win_open), None::<&gio::Cancellable>, move |choice| {
                let file = match choice {
                    Ok(file) => file,
                    Err(error) if crate::ui::dialogs::is_dialog_cancelled(&error) => {
                        status_pick.set_text("Restore cancelled");
                        return;
                    }
                    Err(error) => {
                        let msg = format!("Could not open restore dialog: {error}");
                        status_pick.set_text(&msg);
                        show_alert(&win_pick, "Restore Failed", &msg);
                        return;
                    }
                };

                let Some(source_path) = file.path() else {
                    status_pick.set_text("Selected backup location is not a local file.");
                    return;
                };

                let source_name = source_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("selected file");
                let target_name = active_db_display_name(&state_pick);
                let (confirm_msg, confirm_detail) =
                    restore_confirmation_copy(&driver_id, &target_name, source_name);

                let confirm = AlertDialog::builder()
                    .modal(true)
                    .message(confirm_msg)
                    .detail(confirm_detail)
                    .buttons(["Cancel", "Restore"])
                    .cancel_button(0)
                    .default_button(0)
                    .build();

                let win_run = win_pick.clone();
                let state_run = state_pick.clone();
                let status_run = status_pick.clone();
                let editor_run = editor_pick.clone();
                let results_run = results_pick.clone();
                let schema_run = schema_pick.clone();

                confirm.choose(Some(&win_pick), None::<&gio::Cancellable>, move |btn| {
                    if !matches!(btn, Ok(1)) {
                        status_run.set_text("Restore cancelled");
                        return;
                    }

                    if state_run.busy.get() {
                        return;
                    }
                    let session_borrow = state_run.session.borrow();
                    let Some(session) = session_borrow.as_ref() else {
                        status_run.set_text("Connect to a database first");
                        return;
                    };

                    state_run.busy.set(true);
                    sync_execution_actions(
                        &win_run,
                        state_run.capabilities(),
                        true,
                        state_run.has_tabs.get(),
                    );
                    status_run.set_text("Restoring database…");

                    let win_done = win_run.clone();
                    let state_done = state_run.clone();
                    let status_done = status_run.clone();
                    let editor_done = editor_run.clone();
                    let results_done = results_run.clone();
                    let schema_done = schema_run.clone();

                    session.restore_database(source_path, move |outcome| {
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
                                let name = report
                                    .source
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("backup");

                                if let Ok(snapshot) = report.schema {
                                    schema_done.refresh(&snapshot);
                                    editor_done.set_schema(Some(&snapshot));
                                    editor_done.revalidate_all_tabs();
                                }

                                status_done
                                    .set_text(&format!("Database restored from {name} ({dur})"));
                                results_done.show_message(&format!(
                                    "Database restored successfully from:\n{}\nDuration: {dur}",
                                    report.source.display()
                                ));
                                show_alert(
                                    &win_done,
                                    "Restore Complete",
                                    &format!(
                                        "Restored database from {} ({dur}).",
                                        report.source.display()
                                    ),
                                );
                            }
                            Err(error) => {
                                let msg = format!("Restore failed: {error}");
                                status_done.set_text(&msg);
                                results_done.show_message(&msg);
                                show_alert(&win_done, "Restore Failed", &error.to_string());
                            }
                        }
                    });
                });
            });
        });
    });

    window.add_action(&action);
}
