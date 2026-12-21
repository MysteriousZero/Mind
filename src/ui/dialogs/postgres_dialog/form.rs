use super::field_label;
use super::form_ops::{attach_form_signals, build_sync_tls};
use crate::db::backend::ConnectionConfig;
use crate::db::keyring;
use crate::db::postgres::tls::PgSslMode;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, Button, CheckButton, DropDown, Entry, Expander, Grid, Label, Orientation,
    PasswordEntry, Window,
};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) struct PostgresForm {
    pub widget: GtkBox,
    pub(super) compact: bool,
    pub(super) name_entry: Entry,
    pub(super) host_entry: Entry,
    pub(super) port_entry: Entry,
    pub(super) db_entry: Entry,
    pub(super) user_entry: Entry,
    pub(super) password_entry: PasswordEntry,
    pub(super) remember_check: CheckButton,
    pub(super) forget_btn: Button,
    pub(super) ssl_dropdown: DropDown,
    pub(super) ca_entry: Entry,
    pub(super) ca_browse_btn: Button,
    pub(super) sync_tls: Rc<dyn Fn()>,
    pub(super) has_stored_secret: Rc<Cell<bool>>,
    pub(super) keyring_available: bool,
    pub(super) original_key: Option<String>,
    pub(super) original_user: Option<String>,
}

impl PostgresForm {
    pub(crate) fn build(
        parent: &Window,
        initial_name: Option<&str>,
        initial: Option<&ConnectionConfig>,
        compact: bool,
        on_feedback: impl Fn(&str, bool) + 'static,
    ) -> Self {
        let widget = GtkBox::new(Orientation::Vertical, 10);
        let grid = Grid::new();
        grid.set_row_spacing(8);
        grid.set_column_spacing(12);

        let name_entry = Entry::new();
        name_entry.set_hexpand(true);
        name_entry.set_placeholder_text(Some("Optional alias (e.g. Prod Analytics)"));
        if let Some(name) = initial_name {
            name_entry.set_text(name);
        }

        let host_entry = Entry::new();
        host_entry.set_hexpand(true);
        host_entry.set_placeholder_text(Some("localhost"));
        if let Some(host) = initial.and_then(|c| c.param("host")) {
            host_entry.set_text(host);
        } else if !compact {
            host_entry.set_text("localhost");
        }

        let port_entry = Entry::new();
        port_entry.set_hexpand(true);
        port_entry.set_text(initial.and_then(|c| c.param("port")).unwrap_or("5432"));

        let db_entry = Entry::new();
        db_entry.set_hexpand(true);
        db_entry.set_placeholder_text(Some("postgres"));
        if let Some(db) = initial.and_then(|c| c.param("database")) {
            db_entry.set_text(db);
        } else if !compact {
            db_entry.set_text("postgres");
        }

        let user_entry = Entry::new();
        user_entry.set_hexpand(true);
        user_entry.set_placeholder_text(Some("postgres"));
        if let Some(user) = initial.and_then(|c| c.param("user")) {
            user_entry.set_text(user);
        } else if !compact {
            user_entry.set_text("postgres");
        }

        let password_entry = PasswordEntry::new();
        password_entry.set_hexpand(true);
        password_entry.set_show_peek_icon(true);

        let keyring_available = keyring::is_keyring_available();
        let original_key = initial.map(ConnectionConfig::connection_key);
        let original_user = initial
            .and_then(|c| c.param("user"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut preloaded_from_keyring = false;
        if keyring_available
            && let (Some(k), Some(u)) = (original_key.as_deref(), original_user.as_deref())
            && let Ok(Some(saved_pw)) = keyring::lookup_password(k, u)
        {
            password_entry.set_text(&saved_pw);
            preloaded_from_keyring = true;
        }
        let has_stored_secret = Rc::new(Cell::new(preloaded_from_keyring));

        let remember_row = GtkBox::new(Orientation::Horizontal, 8);
        remember_row.set_hexpand(true);
        let remember_label = if compact {
            "Save this connection"
        } else {
            "Remember password in OS keyring"
        };
        let remember_check = CheckButton::with_label(remember_label);
        remember_check.set_hexpand(true);
        remember_check.set_sensitive(compact || keyring_available);
        remember_check.set_active(if compact {
            true
        } else {
            preloaded_from_keyring
        });
        if !compact && !keyring_available {
            remember_check.set_tooltip_text(Some(
                "No D-Bus Secret Service (OS keyring) detected in this session.",
            ));
        }

        let forget_btn = Button::with_label("Forget");
        forget_btn.add_css_class("flat");
        forget_btn.set_visible(!compact && preloaded_from_keyring);
        remember_row.append(&remember_check);
        remember_row.append(&forget_btn);

        let ssl_labels: Vec<&str> = PgSslMode::ALL.iter().map(|m| m.label()).collect();
        let ssl_dropdown = DropDown::from_strings(&ssl_labels);
        ssl_dropdown.set_hexpand(true);
        let initial_ssl = initial
            .and_then(|c| PgSslMode::from_config(c).ok())
            .unwrap_or_default();
        let initial_ssl_idx = PgSslMode::ALL
            .iter()
            .position(|&m| m == initial_ssl)
            .unwrap_or(0) as u32;
        ssl_dropdown.set_selected(initial_ssl_idx);

        let ca_row = GtkBox::new(Orientation::Horizontal, 6);
        ca_row.set_hexpand(true);
        let ca_entry = Entry::new();
        ca_entry.set_hexpand(true);
        ca_entry.set_placeholder_text(Some("System trust store (optional PEM path)"));
        if let Some(ca_path) = initial.and_then(|c| c.param("sslrootcert")) {
            ca_entry.set_text(ca_path);
        }
        let ca_browse_btn = Button::with_label("Browse…");
        ca_row.append(&ca_entry);
        ca_row.append(&ca_browse_btn);

        let note = Label::new(None);
        note.set_xalign(0.0);
        note.set_wrap(true);
        note.add_css_class("caption");

        if compact {
            grid.attach(&field_label("Host"), 0, 0, 1, 1);
            grid.attach(&host_entry, 1, 0, 1, 1);
            grid.attach(&field_label("Port"), 0, 1, 1, 1);
            grid.attach(&port_entry, 1, 1, 1, 1);
            grid.attach(&field_label("Database"), 0, 2, 1, 1);
            grid.attach(&db_entry, 1, 2, 1, 1);
            grid.attach(&field_label("User"), 0, 3, 1, 1);
            grid.attach(&user_entry, 1, 3, 1, 1);
            grid.attach(&field_label("Password"), 0, 4, 1, 1);
            grid.attach(&password_entry, 1, 4, 1, 1);
            grid.attach(&remember_row, 1, 5, 1, 1);
            widget.append(&grid);

            let adv_box = GtkBox::new(Orientation::Vertical, 8);
            adv_box.set_margin_top(6);
            let adv_grid = Grid::new();
            adv_grid.set_row_spacing(8);
            adv_grid.set_column_spacing(12);
            adv_grid.attach(&field_label("Profile name"), 0, 0, 1, 1);
            adv_grid.attach(&name_entry, 1, 0, 1, 1);
            adv_grid.attach(&field_label("SSL mode"), 0, 1, 1, 1);
            adv_grid.attach(&ssl_dropdown, 1, 1, 1, 1);
            adv_grid.attach(&field_label("Root CA cert"), 0, 2, 1, 1);
            adv_grid.attach(&ca_row, 1, 2, 1, 1);
            adv_box.append(&adv_grid);
            adv_box.append(&note);

            let expander = Expander::new(Some("Options (alias, TLS/SSL)"));
            expander.set_child(Some(&adv_box));
            widget.append(&expander);
        } else {
            grid.attach(&field_label("Profile name"), 0, 0, 1, 1);
            grid.attach(&name_entry, 1, 0, 1, 1);
            grid.attach(&field_label("Host"), 0, 1, 1, 1);
            grid.attach(&host_entry, 1, 1, 1, 1);
            grid.attach(&field_label("Port"), 0, 2, 1, 1);
            grid.attach(&port_entry, 1, 2, 1, 1);
            grid.attach(&field_label("Database"), 0, 3, 1, 1);
            grid.attach(&db_entry, 1, 3, 1, 1);
            grid.attach(&field_label("User"), 0, 4, 1, 1);
            grid.attach(&user_entry, 1, 4, 1, 1);
            grid.attach(&field_label("Password"), 0, 5, 1, 1);
            grid.attach(&password_entry, 1, 5, 1, 1);
            grid.attach(&remember_row, 1, 6, 1, 1);
            grid.attach(&field_label("SSL mode"), 0, 7, 1, 1);
            grid.attach(&ssl_dropdown, 1, 7, 1, 1);
            grid.attach(&field_label("Root CA cert"), 0, 8, 1, 1);
            grid.attach(&ca_row, 1, 8, 1, 1);
            widget.append(&grid);
            widget.append(&note);
        }

        let sync_tls = build_sync_tls(
            &ssl_dropdown,
            &ca_entry,
            &ca_browse_btn,
            &remember_check,
            &note,
            keyring_available,
        );
        (sync_tls)();

        let form = Self {
            widget,
            compact,
            name_entry,
            host_entry,
            port_entry,
            db_entry,
            user_entry,
            password_entry,
            remember_check,
            forget_btn,
            ssl_dropdown,
            ca_entry,
            ca_browse_btn,
            sync_tls,
            has_stored_secret,
            keyring_available,
            original_key,
            original_user,
        };

        {
            let form_forget = form.clone();
            form.forget_btn.clone().connect_clicked(move |_| {
                if let Ok((_, cfg)) = form_forget.read_inputs() {
                    let key = cfg.connection_key();
                    let user = cfg.param("user").unwrap_or("");
                    let _ = keyring::delete_password(&key, user);
                }
                if let (Some(k), Some(u)) = (
                    form_forget.original_key.as_deref(),
                    form_forget.original_user.as_deref(),
                ) {
                    let _ = keyring::delete_password(k, u);
                }
                form_forget.password_entry.set_text("");
                form_forget.remember_check.set_active(false);
                form_forget.has_stored_secret.set(false);
                form_forget.forget_btn.set_visible(false);
                on_feedback("Removed saved password from OS keyring.", false);
            });
        }

        attach_form_signals(&form, parent);
        form
    }
}
