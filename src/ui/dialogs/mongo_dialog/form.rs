use super::keyring::{attach_ca_picker, attach_forget_handler};
use super::layout::attach_grid_rows;
use crate::db::backend::ConnectionConfig;
use crate::db::keyring;
use crate::db::mongodb::MongoTlsMode;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, Button, CheckButton, DropDown, Entry, Grid, Orientation, PasswordEntry,
    StringList, Window,
};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) struct MongoForm {
    pub widget: GtkBox,
    pub(super) name_entry: Entry,
    pub(super) host_entry: Entry,
    pub(super) port_entry: Entry,
    pub(super) db_entry: Entry,
    pub(super) user_entry: Entry,
    pub(super) auth_source_entry: Entry,
    pub(super) password_entry: PasswordEntry,
    pub(super) remember_check: CheckButton,
    pub(super) ssl_dropdown: DropDown,
    pub(super) ca_entry: Entry,
    pub(super) uri_entry: Entry,
    pub(super) sync_tls: Rc<dyn Fn()>,
    pub(super) has_stored_secret: Rc<Cell<bool>>,
    pub(super) user_touched_ssl: Rc<Cell<bool>>,
    pub(super) keyring_available: bool,
    pub(super) original_key: Option<String>,
    pub(super) original_user: Option<String>,
}

impl MongoForm {
    pub(crate) fn build(
        parent: &Window,
        initial_name: Option<&str>,
        initial: Option<&ConnectionConfig>,
        compact: bool,
        on_feedback: impl Fn(&str, bool) + Clone + 'static,
    ) -> Self {
        let widget = GtkBox::new(Orientation::Vertical, 10);
        let grid = Grid::new();
        grid.set_row_spacing(if compact { 6 } else { 8 });
        grid.set_column_spacing(12);

        let name_entry = Entry::new();
        name_entry.set_placeholder_text(Some("Optional alias (e.g. Local MongoDB)"));
        if let Some(name) = initial_name {
            name_entry.set_text(name);
        }

        let host_entry = Entry::new();
        host_entry.set_placeholder_text(Some("localhost"));
        host_entry.set_text(initial.and_then(|c| c.param("host")).unwrap_or("localhost"));

        let port_entry = Entry::new();
        port_entry.set_placeholder_text(Some("27017"));
        port_entry.set_text(initial.and_then(|c| c.param("port")).unwrap_or("27017"));

        let db_entry = Entry::new();
        db_entry.set_placeholder_text(Some("Optional database (default: test)"));
        if let Some(db) = initial.and_then(|c| c.param("database")) {
            db_entry.set_text(db);
        }

        let user_entry = Entry::new();
        user_entry.set_placeholder_text(Some("Optional user"));
        user_entry.set_text(initial.and_then(|c| c.param("user")).unwrap_or(""));

        let auth_source_entry = Entry::new();
        auth_source_entry.set_placeholder_text(Some("authSource (e.g. admin)"));
        if let Some(src) = initial.and_then(|c| c.param("authSource")) {
            auth_source_entry.set_text(src);
        }

        let password_entry = PasswordEntry::new();
        password_entry.set_show_peek_icon(true);

        let keyring_available = keyring::is_keyring_available();
        let mut stored_password = None;
        let original_key = initial.map(ConnectionConfig::connection_key);
        let original_user = initial
            .and_then(|c| c.param("user"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if let Some(pw) = initial.and_then(|c| c.param("password")) {
            password_entry.set_text(pw);
        } else if keyring_available
            && let (Some(key), Some(user)) = (original_key.as_deref(), original_user.as_deref())
            && let Ok(Some(pw)) = keyring::lookup_password(key, user)
        {
            password_entry.set_text(&pw);
            stored_password = Some(pw);
        }
        let has_stored_secret = Rc::new(Cell::new(stored_password.is_some()));

        let initial_ssl = initial
            .and_then(|c| c.param("sslmode"))
            .and_then(|s| MongoTlsMode::parse(s).ok())
            .unwrap_or_else(|| {
                initial
                    .map(MongoTlsMode::default_for_config)
                    .unwrap_or(MongoTlsMode::Disable)
            });
        let ssl_labels: Vec<&str> = MongoTlsMode::ALL.iter().map(|m| m.label()).collect();
        let ssl_dropdown =
            DropDown::new(Some(StringList::new(&ssl_labels)), None::<gtk::Expression>);
        ssl_dropdown.set_selected(initial_ssl.to_index());

        let ca_row = GtkBox::new(Orientation::Horizontal, 6);
        let ca_entry = Entry::new();
        ca_entry.set_placeholder_text(Some("Optional root CA certificate (.pem / .crt)"));
        ca_entry.set_hexpand(true);
        if let Some(ca) = initial.and_then(|c| c.param("sslrootcert")) {
            ca_entry.set_text(ca);
        }
        let ca_browse_btn = Button::with_label("Browse…");
        ca_row.append(&ca_entry);
        ca_row.append(&ca_browse_btn);

        let uri_entry = Entry::new();
        uri_entry.set_placeholder_text(Some("Optional mongodb:// or mongodb+srv:// URI"));
        if let Some(uri) = initial.and_then(|c| c.param("uri")) {
            uri_entry.set_text(uri);
        }

        attach_grid_rows(
            &grid,
            compact,
            &name_entry,
            &host_entry,
            &port_entry,
            &db_entry,
            &user_entry,
            &password_entry,
            &auth_source_entry,
            &ssl_dropdown,
            &ca_row,
            &uri_entry,
        );

        let pw_row = GtkBox::new(Orientation::Horizontal, 8);
        let remember_check = CheckButton::with_label(if keyring_available {
            "Save connection and store password in keyring"
        } else {
            "Save this connection"
        });
        remember_check.set_active(true);
        remember_check.set_hexpand(true);
        let forget_btn = Button::with_label("Forget password");
        forget_btn.add_css_class("flat");
        forget_btn.set_visible(has_stored_secret.get());
        pw_row.append(&remember_check);
        pw_row.append(&forget_btn);

        let insecure_warning = gtk::Label::new(Some(
            "Warning: Certificate verification is disabled. Only use this for local/testing servers.",
        ));
        insecure_warning.add_css_class("error-label");
        insecure_warning.set_xalign(0.0);
        insecure_warning.set_wrap(true);

        let user_touched_ssl =
            Rc::new(Cell::new(initial.is_some_and(|c| {
                c.param("sslmode").is_some_and(|s| !s.trim().is_empty())
            })));
        let programmatic_ssl = Rc::new(Cell::new(false));

        let sync_tls = Rc::new({
            let ssl_dropdown = ssl_dropdown.clone();
            let ca_entry = ca_entry.clone();
            let ca_browse_btn = ca_browse_btn.clone();
            let insecure_warning = insecure_warning.clone();
            move || {
                let mode = MongoTlsMode::from_index(ssl_dropdown.selected());
                let enabled = mode.uses_root_cert();
                ca_entry.set_sensitive(enabled);
                ca_browse_btn.set_sensitive(enabled);
                insecure_warning.set_visible(mode.is_insecure());
            }
        });
        sync_tls();
        {
            let sync = sync_tls.clone();
            let touched = user_touched_ssl.clone();
            let prog = programmatic_ssl.clone();
            ssl_dropdown.connect_selected_notify(move |_| {
                if !prog.get() {
                    touched.set(true);
                }
                sync();
            });
        }
        {
            let auto_select_tls = {
                let host_e = host_entry.clone();
                let uri_e = uri_entry.clone();
                let ssl_dd = ssl_dropdown.clone();
                let touched = user_touched_ssl.clone();
                let prog = programmatic_ssl.clone();
                Rc::new(move || {
                    if touched.get() {
                        return;
                    }
                    let mut tmp = ConnectionConfig::new("mongodb");
                    let h = host_e.text().trim().to_string();
                    let u = uri_e.text().trim().to_string();
                    if !h.is_empty() {
                        tmp = tmp.with_param("host", h);
                    }
                    if !u.is_empty() {
                        tmp = tmp.with_param("uri", u);
                    }
                    let mode = MongoTlsMode::default_for_config(&tmp);
                    prog.set(true);
                    ssl_dd.set_selected(mode.to_index());
                    prog.set(false);
                })
            };
            let cb1 = auto_select_tls.clone();
            host_entry.connect_changed(move |_| cb1());
            uri_entry.connect_changed(move |_| auto_select_tls());
        }

        attach_ca_picker(parent, &ca_browse_btn, &ca_entry, on_feedback.clone());
        attach_forget_handler(
            &forget_btn,
            &host_entry,
            &port_entry,
            &db_entry,
            &user_entry,
            &password_entry,
            &has_stored_secret,
            original_key.clone(),
            original_user.clone(),
            on_feedback,
        );

        widget.append(&grid);
        widget.append(&insecure_warning);
        widget.append(&pw_row);

        Self {
            widget,
            name_entry,
            host_entry,
            port_entry,
            db_entry,
            user_entry,
            auth_source_entry,
            password_entry,
            remember_check,
            ssl_dropdown,
            ca_entry,
            uri_entry,
            sync_tls,
            has_stored_secret,
            user_touched_ssl,
            keyring_available,
            original_key,
            original_user,
        }
    }
}
