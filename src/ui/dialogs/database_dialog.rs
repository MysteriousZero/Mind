use gtk::gio;
use gtk::prelude::*;
use gtk::{FileDialog, FileFilter, Window};
use std::path::PathBuf;

pub fn pick_sqlite_file(
    parent: &impl IsA<Window>,
    create_new: bool,
    on_error: impl FnOnce(String) + 'static,
    on_picked: impl FnOnce(PathBuf) + 'static,
) {
    let dialog = FileDialog::new();
    dialog.set_title(if create_new {
        "Create SQLite database"
    } else {
        "Open SQLite database"
    });
    dialog.set_accept_label(Some(if create_new { "Create" } else { "Open" }));
    dialog.set_modal(true);

    let filter = FileFilter::new();
    filter.set_name(Some("SQLite databases"));
    filter.add_pattern("*.db");
    filter.add_pattern("*.sqlite");
    filter.add_pattern("*.sqlite3");

    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&filter);

    dialog.set_filters(Some(&filters));
    dialog.set_default_filter(Some(&filter));

    if create_new {
        dialog.set_initial_name(Some("untitled.db"));
    }

    let handle_result = move |result: Result<gio::File, gtk::glib::Error>| match result {
        Ok(file) => {
            if let Some(path) = file.path() {
                on_picked(path);
            } else {
                on_error("Selected location is not a local file.".to_string());
            }
        }
        Err(error) if !crate::ui::dialogs::is_dialog_cancelled(&error) => {
            on_error(format!("Could not open file chooser: {error}"));
        }
        Err(_) => {}
    };

    if create_new {
        dialog.save(Some(parent), None::<&gio::Cancellable>, handle_result);
    } else {
        dialog.open(Some(parent), None::<&gio::Cancellable>, handle_result);
    }
}
