mod dialog;
mod form;
mod form_ops;

pub use dialog::show_postgres_connection_dialog;
pub(crate) use form::PostgresForm;

use crate::db::backend::{ConnectionConfig, DatabaseBackend};
use crate::db::keyring;
use crate::db::registry::DriverRegistry;
use gtk::prelude::*;
use gtk::{Label, Window};
use std::sync::Arc;
use std::thread;

pub(super) fn field_label(text: &str) -> Label {
    let label = Label::new(Some(text));
    label.set_xalign(0.0);
    label.add_css_class("dim-label");
    label
}

pub struct PostgresDialogResult {
    pub custom_name: Option<String>,
    pub config: ConnectionConfig,
    pub backend: Box<dyn DatabaseBackend>,
}

pub(crate) fn spawn_connect_task(
    dialog: &Window,
    registry: Arc<DriverRegistry>,
    config: ConnectionConfig,
    on_done: impl FnOnce(crate::db::error::DbResult<Box<dyn DatabaseBackend>>) + 'static,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let res = registry.connect(&config);
        let _ = tx.send(res);
    });

    let dialog_poll = dialog.clone();
    let mut callback = Some(on_done);
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(25), move || {
        match rx.try_recv() {
            Ok(outcome) => {
                if !dialog_poll.is_visible() {
                    return gtk::glib::ControlFlow::Break;
                }
                if let Some(cb) = callback.take() {
                    cb(outcome);
                }
                gtk::glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                if !dialog_poll.is_visible() {
                    gtk::glib::ControlFlow::Break
                } else {
                    gtk::glib::ControlFlow::Continue
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                if !dialog_poll.is_visible() {
                    return gtk::glib::ControlFlow::Break;
                }
                if let Some(cb) = callback.take() {
                    cb(Err(crate::db::error::DbError::InvalidOperation(
                        "Connection worker terminated unexpectedly.".to_string(),
                    )));
                }
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

pub(crate) fn sync_keyring_secret(
    remember: bool,
    had_stored_secret: bool,
    original_key: Option<&str>,
    original_user: Option<&str>,
    custom_name: Option<&str>,
    config: &ConnectionConfig,
) -> Result<(), String> {
    let new_key = config.connection_key();
    let new_user = config.param("user").map(str::trim).unwrap_or("");
    let password = config.param("password").unwrap_or("");

    let endpoint_changed =
        original_key.is_some_and(|k| k != new_key) || original_user.is_some_and(|u| u != new_user);
    if endpoint_changed
        && let (Some(old_key), Some(old_user)) = (original_key, original_user)
        && !old_user.is_empty()
    {
        let _ = keyring::delete_password(old_key, old_user);
    }

    if remember && !password.is_empty() && !new_user.is_empty() {
        let display = custom_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| config.display_name());
        let label = format!("Mind PostgreSQL ({display} - {new_user})");
        keyring::store_password(&new_key, new_user, &label, password)?;
    } else if !remember && had_stored_secret && !new_user.is_empty() {
        keyring::delete_password(&new_key, new_user)?;
    }
    Ok(())
}
