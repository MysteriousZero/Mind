use crate::db::query::QueryResult;
use crate::ui::components::results::export::{format_query_result_csv, format_query_result_json};
use gtk::gio;
use gtk::prelude::*;
use gtk::{AlertDialog, ApplicationWindow, FileDialog, FileFilter, Label};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy)]
pub enum ExportFormat {
    Csv,
    Json,
}

impl ExportFormat {
    fn title(self) -> &'static str {
        match self {
            Self::Csv => "Export Results as CSV",
            Self::Json => "Export Results as JSON",
        }
    }

    fn filter_name(self) -> &'static str {
        match self {
            Self::Csv => "CSV files (*.csv)",
            Self::Json => "JSON files (*.json)",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    fn format(self, result: &QueryResult) -> String {
        match self {
            Self::Csv => format_query_result_csv(result),
            Self::Json => format_query_result_json(result),
        }
    }
}

pub fn show_export_dialog(
    window: &ApplicationWindow,
    suggested_stem: &str,
    format: ExportFormat,
    result: QueryResult,
    status: &Label,
) {
    let dialog = FileDialog::new();
    dialog.set_title(format.title());
    dialog.set_accept_label(Some("Export"));
    dialog.set_modal(true);

    let ext = format.extension();
    let filter = FileFilter::new();
    filter.set_name(Some(format.filter_name()));
    filter.add_pattern(&format!("*.{ext}"));

    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&filter);
    dialog.set_filters(Some(&filters));
    dialog.set_default_filter(Some(&filter));
    dialog.set_initial_name(Some(&format!("{suggested_stem}.{ext}")));

    let status_done = status.clone();
    let win_for_err = window.clone();
    dialog.save(Some(window), None::<&gio::Cancellable>, move |choice| {
        let file = match choice {
            Ok(file) => file,
            Err(error) if crate::ui::dialogs::is_dialog_cancelled(&error) => {
                status_done.set_text("Export cancelled");
                return;
            }
            Err(error) => {
                let msg = format!("Could not open export dialog: {error}");
                eprintln!("{msg}");
                status_done.set_text(&msg);
                AlertDialog::builder()
                    .modal(true)
                    .message("Export failed")
                    .detail(&msg)
                    .build()
                    .show(Some(&win_for_err));
                return;
            }
        };

        let Some(mut path) = file.path() else {
            status_done.set_text("Selected export location is not a local file.");
            return;
        };
        if path.extension().is_none() {
            path.set_extension(ext);
        }

        let payload = format.format(&result);
        let row_count = result.rows.len();
        write_export_file(&path, &payload, row_count, &status_done);
    });
}

fn write_export_file(path: &PathBuf, payload: &str, row_count: usize, status: &Label) {
    match fs::write(path, payload) {
        Ok(()) => {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file");
            status.set_text(&format!("Exported {row_count} row(s) to {name}"));
        }
        Err(error) => {
            status.set_text(&format!("Export failed: {error}"));
        }
    }
}
