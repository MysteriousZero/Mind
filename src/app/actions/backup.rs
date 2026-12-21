use gtk::gio;
use gtk::prelude::*;
use gtk::{AlertDialog, ApplicationWindow, FileDialog, FileFilter, Label};
use std::path::Path;

use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::format_duration_ms;
use crate::app::actions::transaction::confirm_if_in_transaction;
use crate::app::state::AppState;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;

fn sqlite_file_filter() -> (gio::ListStore, FileFilter) {
    let filter = FileFilter::new();
    filter.set_name(Some("SQLite databases (*.db, *.sqlite, *.sqlite3)"));
    filter.add_pattern("*.db");
    filter.add_pattern("*.sqlite");
    filter.add_pattern("*.sqlite3");

    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&filter);
    (filters, filter)
}

fn mongo_archive_file_filter() -> (gio::ListStore, FileFilter) {
    let archive = FileFilter::new();
    archive.set_name(Some("MongoDB archives (*.archive, *.gz)"));
    archive.add_pattern("*.archive");
    archive.add_pattern("*.gz");

    let all = FileFilter::new();
    all.set_name(Some("All files"));
    all.add_pattern("*");

    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&archive);
    filters.append(&all);
    (filters, archive)
}

fn file_filter_for_driver(driver_id: &str) -> (gio::ListStore, FileFilter) {
    match driver_id {
        "mongodb" => mongo_archive_file_filter(),
        "postgres" => {
            let dump = FileFilter::new();
            dump.set_name(Some("PostgreSQL custom dumps (*.dump, *.backup)"));
            dump.add_pattern("*.dump");
            dump.add_pattern("*.backup");

            let all = FileFilter::new();
            all.set_name(Some("All files"));
            all.add_pattern("*");

            let filters = gio::ListStore::new::<FileFilter>();
            filters.append(&dump);
            filters.append(&all);
            (filters, dump)
        }
        "mysql" => {
            let sql = FileFilter::new();
            sql.set_name(Some("MySQL SQL dumps (*.sql)"));
            sql.add_pattern("*.sql");

            let all = FileFilter::new();
            all.set_name(Some("All files"));
            all.add_pattern("*");

            let filters = gio::ListStore::new::<FileFilter>();
            filters.append(&sql);
            filters.append(&all);
            (filters, sql)
        }
        _ => sqlite_file_filter(),
    }
}

fn restore_confirmation_copy(
    driver_id: &str,
    target_name: &str,
    source_name: &str,
) -> (&'static str, String) {
    if driver_id == "mongodb" {
        (
            "Restore MongoDB collections from backup?",
            format!(
                "This will drop and replace collections in \"{target_name}\" that are present in \"{source_name}\". Existing collections not in the archive will remain unchanged. This action cannot be undone."
            ),
        )
    } else {
        (
            "Restore database from backup?",
            format!(
                "This will replace all tables and data in \"{target_name}\" with \"{source_name}\". This action cannot be undone."
            ),
        )
    }
}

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

pub fn format_byte_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < MB {
        format!("{:.1} KB", value / KB)
    } else if value < GB {
        format!("{:.1} MB", value / MB)
    } else {
        format!("{:.2} GB", value / GB)
    }
}

pub fn suggested_backup_filename(connection_key: Option<&str>) -> String {
    let stem = connection_key
        .and_then(|key| Path::new(key).file_stem())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("database");
    format!("{stem}-backup.db")
}

pub fn suggested_backup_filename_for_driver(
    driver_id: &str,
    connection_key: Option<&str>,
) -> String {
    if driver_id == "sqlite" {
        return suggested_backup_filename(connection_key);
    }
    let stem = connection_key
        .and_then(|k| k.split('|').next())
        .and_then(|k| k.split('?').next())
        .and_then(|k| k.rsplit('/').next())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains(':'))
        .unwrap_or(driver_id);
    let ext = default_backup_extension(driver_id);
    format!("{stem}-backup.{ext}")
}

fn backup_dialog_title(driver_id: &str) -> &'static str {
    match driver_id {
        "mongodb" => "Backup MongoDB Database",
        "postgres" => "Backup PostgreSQL Database",
        "mysql" => "Backup MySQL Database",
        _ => "Backup SQLite Database",
    }
}

fn restore_dialog_title(driver_id: &str) -> &'static str {
    match driver_id {
        "mongodb" => "Restore MongoDB Database",
        "postgres" => "Restore PostgreSQL Database",
        "mysql" => "Restore MySQL Database",
        _ => "Restore SQLite Database",
    }
}

fn default_backup_extension(driver_id: &str) -> &'static str {
    match driver_id {
        "mongodb" => "archive.gz",
        "postgres" => "dump",
        "mysql" => "sql",
        _ => "db",
    }
}

fn active_db_display_name(state: &AppState) -> String {
    state
        .connection_key
        .borrow()
        .as_deref()
        .and_then(|key| Path::new(key).file_name())
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("current database")
        .to_string()
}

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

fn install_restore_action(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_byte_sizes_human_readably() {
        assert_eq!(format_byte_size(512), "512 B");
        assert_eq!(format_byte_size(2048), "2.0 KB");
        assert_eq!(format_byte_size(1_572_864), "1.5 MB");
    }

    #[test]
    fn derives_backup_filename_from_connection_key() {
        assert_eq!(
            suggested_backup_filename(Some("/tmp/library.sqlite3")),
            "library-backup.db"
        );
        assert_eq!(suggested_backup_filename(None), "database-backup.db");
    }

    #[test]
    fn derives_mongo_backup_filename_title_and_extension() {
        assert_eq!(backup_dialog_title("mongodb"), "Backup MongoDB Database");
        assert_eq!(backup_dialog_title("sqlite"), "Backup SQLite Database");
        assert_eq!(default_backup_extension("mongodb"), "archive.gz");
        assert_eq!(default_backup_extension("sqlite"), "db");
        assert_eq!(
            suggested_backup_filename_for_driver(
                "mongodb",
                Some("mongodb://alice@localhost:27017/appdb?tls=false|db=appdb")
            ),
            "appdb-backup.archive.gz"
        );
        assert_eq!(
            suggested_backup_filename_for_driver("mongodb", Some("mongodb://localhost:27017")),
            "mongodb-backup.archive.gz"
        );
    }
}
