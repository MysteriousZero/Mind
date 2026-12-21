use crate::db::backend::ConnectionConfig;
use crate::db::keyring;
use crate::ui::dialogs::is_dialog_cancelled;
use gtk::prelude::*;
use gtk::{Button, Entry, FileDialog, FileFilter, PasswordEntry, Window};
use std::cell::Cell;
use std::rc::Rc;

pub(crate) fn sync_mongo_keyring_secret(
    remember: bool,
    had_stored_secret: bool,
    custom_name: Option<&str>,
    config: &ConnectionConfig,
) -> Result<(), String> {
    let new_key = config.connection_key();
    let new_user = config.param("user").map(str::trim).unwrap_or("");
    let password = config.param("password").unwrap_or("");

    if remember && !password.is_empty() && !new_user.is_empty() {
        let display = custom_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| config.display_name());
        let label = format!("Mind MongoDB ({display} - {new_user})");
        keyring::store_password(&new_key, new_user, &label, password)?;
    } else if !remember && had_stored_secret && !new_user.is_empty() {
        keyring::delete_password(&new_key, new_user)?;
    }
    Ok(())
}

pub(crate) fn cleanup_replaced_mongo_secret(
    original_key: Option<&str>,
    original_user: Option<&str>,
    new_config: &ConnectionConfig,
) -> Result<(), String> {
    let new_key = new_config.connection_key();
    let new_user = new_config.param("user").map(str::trim).unwrap_or("");
    let endpoint_changed =
        original_key.is_some_and(|k| k != new_key) || original_user.is_some_and(|u| u != new_user);
    if endpoint_changed
        && let (Some(old_key), Some(old_user)) = (original_key, original_user)
        && !old_user.is_empty()
    {
        keyring::delete_password(old_key, old_user)?;
    }
    Ok(())
}

pub(super) fn attach_ca_picker(
    parent: &Window,
    ca_browse_btn: &Button,
    ca_entry: &Entry,
    on_feedback: impl Fn(&str, bool) + Clone + 'static,
) {
    let parent_pick = parent.clone();
    let ca_entry_pick = ca_entry.clone();
    ca_browse_btn.connect_clicked(move |_| {
        let picker = FileDialog::new();
        picker.set_title("Select MongoDB Root CA Certificate");
        let filter = FileFilter::new();
        filter.set_name(Some("Certificate files (*.pem, *.crt, *.cer)"));
        filter.add_pattern("*.pem");
        filter.add_pattern("*.crt");
        filter.add_pattern("*.cer");
        let filters = gtk::gio::ListStore::new::<FileFilter>();
        filters.append(&filter);
        picker.set_filters(Some(&filters));

        let ca_done = ca_entry_pick.clone();
        let on_fb_done = on_feedback.clone();
        picker.open(
            Some(&parent_pick),
            None::<&gtk::gio::Cancellable>,
            move |result| match result {
                Ok(file) => {
                    if let Some(path) = file.path() {
                        ca_done.set_text(&path.to_string_lossy());
                    }
                }
                Err(err) if is_dialog_cancelled(&err) => {}
                Err(err) => on_fb_done(&format!("Could not select certificate: {err}"), true),
            },
        );
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn attach_forget_handler(
    forget_btn: &Button,
    host_entry: &Entry,
    port_entry: &Entry,
    db_entry: &Entry,
    user_entry: &Entry,
    password_entry: &PasswordEntry,
    has_stored_secret: &Rc<Cell<bool>>,
    original_key: Option<String>,
    original_user: Option<String>,
    on_feedback: impl Fn(&str, bool) + Clone + 'static,
) {
    let host_f = host_entry.clone();
    let port_f = port_entry.clone();
    let db_f = db_entry.clone();
    let user_f = user_entry.clone();
    let pw_f = password_entry.clone();
    let forget_f = forget_btn.clone();
    let stored_flag = has_stored_secret.clone();

    forget_btn.connect_clicked(move |_| {
        let key = original_key.clone().unwrap_or_else(|| {
            ConnectionConfig::new("mongodb")
                .with_param("host", host_f.text().trim())
                .with_param("port", port_f.text().trim())
                .with_param("database", db_f.text().trim())
                .with_param("user", user_f.text().trim())
                .connection_key()
        });
        let user = original_user
            .clone()
            .unwrap_or_else(|| user_f.text().trim().to_string());
        if !user.is_empty() {
            match keyring::delete_password(&key, &user) {
                Ok(()) => {
                    pw_f.set_text("");
                    stored_flag.set(false);
                    forget_f.set_visible(false);
                    on_feedback("Stored password removed from keyring.", false);
                }
                Err(err) => on_feedback(&err, true),
            }
        }
    });
}
