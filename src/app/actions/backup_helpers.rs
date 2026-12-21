use crate::app::state::AppState;
use gtk::gio;
use gtk::{AlertDialog, ApplicationWindow, FileFilter};
use std::path::Path;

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

pub(super) fn file_filter_for_driver(driver_id: &str) -> (gio::ListStore, FileFilter) {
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

pub(super) fn restore_confirmation_copy(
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

pub(super) fn show_alert(window: &ApplicationWindow, title: &str, detail: &str) {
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

pub(super) fn backup_dialog_title(driver_id: &str) -> &'static str {
    match driver_id {
        "mongodb" => "Backup MongoDB Database",
        "postgres" => "Backup PostgreSQL Database",
        "mysql" => "Backup MySQL Database",
        _ => "Backup SQLite Database",
    }
}

pub(super) fn restore_dialog_title(driver_id: &str) -> &'static str {
    match driver_id {
        "mongodb" => "Restore MongoDB Database",
        "postgres" => "Restore PostgreSQL Database",
        "mysql" => "Restore MySQL Database",
        _ => "Restore SQLite Database",
    }
}

pub(super) fn default_backup_extension(driver_id: &str) -> &'static str {
    match driver_id {
        "mongodb" => "archive.gz",
        "postgres" => "dump",
        "mysql" => "sql",
        _ => "db",
    }
}

pub(super) fn active_db_display_name(state: &AppState) -> String {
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
