use crate::db::backend::{ConnectionConfig, DatabaseBackend};
use crate::db::keyring;
use crate::db::postgres::tls::PgSslMode;
use crate::db::registry::DriverRegistry;
use gtk::gio;
use gtk::prelude::*;
use gtk::{
    ApplicationWindow, Box as GtkBox, Button, CheckButton, DropDown, Entry, Expander, FileDialog,
    FileFilter, Grid, Label, Orientation, PasswordEntry, Window,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::thread;

fn field_label(text: &str) -> Label {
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

#[derive(Clone)]
pub(crate) struct PostgresForm {
    pub widget: GtkBox,
    compact: bool,
    name_entry: Entry,
    host_entry: Entry,
    port_entry: Entry,
    db_entry: Entry,
    user_entry: Entry,
    password_entry: PasswordEntry,
    remember_check: CheckButton,
    forget_btn: Button,
    ssl_dropdown: DropDown,
    ca_entry: Entry,
    ca_browse_btn: Button,
    sync_tls: Rc<dyn Fn()>,
    has_stored_secret: Rc<Cell<bool>>,
    keyring_available: bool,
    original_key: Option<String>,
    original_user: Option<String>,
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

        let sync_tls: Rc<dyn Fn()> = {
            let ssl_dropdown = ssl_dropdown.clone();
            let ca_entry = ca_entry.clone();
            let ca_browse_btn = ca_browse_btn.clone();
            let remember_check = remember_check.clone();
            let note = note.clone();

            Rc::new(move || {
                let mode = PgSslMode::ALL
                    .get(ssl_dropdown.selected() as usize)
                    .copied()
                    .unwrap_or_default();
                let ca_enabled = mode != PgSslMode::Disable;
                ca_entry.set_sensitive(ca_enabled);
                ca_browse_btn.set_sensitive(ca_enabled);

                let storage_note = if !keyring_available {
                    "OS keyring unavailable; passwords stay in memory."
                } else if remember_check.is_active() {
                    "Password will be stored in OS keyring, not in Mind config files."
                } else {
                    "Passwords stay in memory for this session only."
                };

                note.remove_css_class("error-label");
                note.remove_css_class("dim-label");
                match mode {
                    PgSslMode::Disable => {
                        note.add_css_class("error-label");
                        note.set_text(&format!(
                            "Warning: Unencrypted connection (use only on trusted local networks). {storage_note}"
                        ));
                    }
                    PgSslMode::Require if ca_entry.text().trim().is_empty() => {
                        note.add_css_class("dim-label");
                        note.set_text(&format!(
                            "Encrypts traffic without verifying server identity. {storage_note}"
                        ));
                    }
                    PgSslMode::Prefer => {
                        note.add_css_class("dim-label");
                        note.set_text(&format!(
                            "Verifies TLS when supported; falls back to plain if SSL off. {storage_note}"
                        ));
                    }
                    _ => {
                        note.add_css_class("dim-label");
                        note.set_text(&format!(
                            "TLS certificate verification enabled. {storage_note}"
                        ));
                    }
                }
            })
        };
        (sync_tls)();

        {
            let sync = sync_tls.clone();
            ssl_dropdown.connect_selected_notify(move |_| sync());
        }
        {
            let sync = sync_tls.clone();
            ca_entry.connect_changed(move |_| sync());
        }
        {
            let sync = sync_tls.clone();
            remember_check.connect_toggled(move |_| sync());
        }
        {
            let dialog_for_browse = parent.clone();
            let ca_entry_for_browse = ca_entry.clone();
            ca_browse_btn.connect_clicked(move |_| {
                let picker = FileDialog::new();
                picker.set_title("Select PostgreSQL Root CA Certificate");
                picker.set_accept_label(Some("Select"));
                picker.set_modal(true);

                let pem_filter = FileFilter::new();
                pem_filter.set_name(Some("Certificate files (*.pem, *.crt, *.cer)"));
                pem_filter.add_pattern("*.pem");
                pem_filter.add_pattern("*.crt");
                pem_filter.add_pattern("*.cer");

                let all_filter = FileFilter::new();
                all_filter.set_name(Some("All files"));
                all_filter.add_pattern("*");

                let filters = gio::ListStore::new::<FileFilter>();
                filters.append(&pem_filter);
                filters.append(&all_filter);
                picker.set_filters(Some(&filters));
                picker.set_default_filter(Some(&pem_filter));

                let ca_entry = ca_entry_for_browse.clone();
                picker.open(
                    Some(&dialog_for_browse),
                    None::<&gio::Cancellable>,
                    move |res| {
                        if let Ok(file) = res
                            && let Some(path) = file.path()
                        {
                            ca_entry.set_text(&path.to_string_lossy());
                        }
                    },
                );
            });
        }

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

        form
    }

    pub(crate) fn read_inputs(&self) -> Result<(Option<String>, ConnectionConfig), String> {
        let alias = self.name_entry.text().trim().to_string();
        let custom_name = (!alias.is_empty()).then_some(alias);
        let host = self.host_entry.text().trim().to_string();
        let port = self.port_entry.text().trim().to_string();
        let database = self.db_entry.text().trim().to_string();
        let user = self.user_entry.text().trim().to_string();
        let password = self.password_entry.text().to_string();
        let ssl_mode = PgSslMode::ALL
            .get(self.ssl_dropdown.selected() as usize)
            .copied()
            .unwrap_or_default();
        let ca_cert = self.ca_entry.text().trim().to_string();

        if host.is_empty() || database.is_empty() || user.is_empty() {
            return Err("Host, Database, and User are required.".to_string());
        }
        if port.parse::<u16>().is_err() {
            return Err("Port must be a number between 1 and 65535.".to_string());
        }

        let mut config = ConnectionConfig::new("postgres")
            .with_param("host", host)
            .with_param("port", port)
            .with_param("database", database)
            .with_param("user", user)
            .with_param("password", password)
            .with_param("sslmode", ssl_mode.as_str());
        if ssl_mode != PgSslMode::Disable && !ca_cert.is_empty() {
            config = config.with_param("sslrootcert", ca_cert);
        }
        Ok((custom_name, config))
    }

    pub(crate) fn save_connection_checked(&self) -> bool {
        self.remember_check.is_active()
    }

    pub(crate) fn set_sensitive(&self, sensitive: bool) {
        self.name_entry.set_sensitive(sensitive);
        self.host_entry.set_sensitive(sensitive);
        self.port_entry.set_sensitive(sensitive);
        self.db_entry.set_sensitive(sensitive);
        self.user_entry.set_sensitive(sensitive);
        self.password_entry.set_sensitive(sensitive);
        self.remember_check
            .set_sensitive(sensitive && (self.compact || self.keyring_available));
        self.forget_btn.set_sensitive(sensitive);
        self.ssl_dropdown.set_sensitive(sensitive);
        if !sensitive {
            self.ca_entry.set_sensitive(false);
            self.ca_browse_btn.set_sensitive(false);
        } else {
            (self.sync_tls)();
        }
    }

    pub(crate) fn sync_keyring(
        &self,
        custom_name: Option<&str>,
        config: &ConnectionConfig,
        remember: bool,
    ) -> Result<(), String> {
        if !self.keyring_available {
            return Ok(());
        }
        sync_keyring_secret(
            remember,
            self.has_stored_secret.get(),
            self.original_key.as_deref(),
            self.original_user.as_deref(),
            custom_name,
            config,
        )
    }

    pub(crate) fn connect_activate(&self, on_submit: impl Fn() + Clone + 'static) {
        for entry in [
            &self.name_entry,
            &self.host_entry,
            &self.port_entry,
            &self.db_entry,
            &self.user_entry,
        ] {
            let submit = on_submit.clone();
            entry.connect_activate(move |_| submit());
        }
        let submit = on_submit;
        self.password_entry.connect_activate(move |_| submit());
    }

    pub(crate) fn grab_default_focus(&self, has_initial: bool) {
        if has_initial && self.password_entry.text().is_empty() {
            self.password_entry.grab_focus();
        } else if !has_initial {
            self.host_entry.grab_focus();
        }
    }
}

pub fn show_postgres_connection_dialog(
    parent: &ApplicationWindow,
    initial_name: Option<&str>,
    initial: Option<ConnectionConfig>,
    initial_error: Option<&str>,
    registry: Arc<DriverRegistry>,
    on_save_profile: impl FnOnce(Option<&str>, ConnectionConfig) + 'static,
    on_connected: impl FnOnce(PostgresDialogResult) + 'static,
) {
    let dialog_title = if initial.is_some() {
        "PostgreSQL Connection Profile"
    } else {
        "Connect to PostgreSQL"
    };
    let dialog = Window::builder()
        .title(dialog_title)
        .transient_for(parent)
        .modal(true)
        .default_width(510)
        .resizable(false)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 12);
    outer.set_margin_start(18);
    outer.set_margin_end(18);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);

    let feedback_label = Label::new(None);
    feedback_label.set_xalign(0.0);
    feedback_label.set_wrap(true);
    if let Some(err) = initial_error {
        feedback_label.add_css_class("error-label");
        feedback_label.set_text(err);
        feedback_label.set_visible(true);
    } else {
        feedback_label.set_visible(false);
    }

    let show_feedback = {
        let feedback_label = feedback_label.clone();
        Rc::new(move |text: &str, is_error: bool| {
            if is_error {
                feedback_label.remove_css_class("plan-badge-ok");
                feedback_label.add_css_class("error-label");
            } else {
                feedback_label.remove_css_class("error-label");
                feedback_label.add_css_class("plan-badge-ok");
            }
            feedback_label.set_text(text);
            feedback_label.set_visible(true);
        })
    };

    let form = PostgresForm::build(&dialog, initial_name, initial.as_ref(), false, {
        let show = show_feedback.clone();
        move |msg, is_err| show(msg, is_err)
    });
    outer.append(&form.widget);
    outer.append(&feedback_label);

    let footer = GtkBox::new(Orientation::Horizontal, 8);
    let test_btn = Button::with_label("Test Connection");
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let cancel_btn = Button::with_label("Cancel");
    let save_btn = Button::with_label("Save Profile");
    let connect_btn = Button::with_label("Connect");
    connect_btn.add_css_class("suggested-action");

    footer.append(&test_btn);
    footer.append(&spacer);
    footer.append(&cancel_btn);
    footer.append(&save_btn);
    footer.append(&connect_btn);
    outer.append(&footer);

    dialog.set_child(Some(&outer));

    let set_busy = {
        let form = form.clone();
        let test_btn = test_btn.clone();
        let cancel_btn = cancel_btn.clone();
        let save_btn = save_btn.clone();
        let connect_btn = connect_btn.clone();

        Rc::new(move |busy: bool, connect_label: &str, test_label: &str| {
            let sensitive = !busy;
            form.set_sensitive(sensitive);
            test_btn.set_sensitive(sensitive);
            cancel_btn.set_sensitive(sensitive);
            save_btn.set_sensitive(sensitive);
            connect_btn.set_sensitive(sensitive);
            connect_btn.set_label(connect_label);
            test_btn.set_label(test_label);
        })
    };

    let on_save_cb = Rc::new(RefCell::new(Some(on_save_profile)));
    {
        let dialog_save = dialog.clone();
        let form = form.clone();
        let show_feedback = show_feedback.clone();
        let on_save_cb = on_save_cb.clone();

        save_btn.connect_clicked(move |_| match form.read_inputs() {
            Ok((custom_name, config)) => {
                if let Err(err) = form.sync_keyring(
                    custom_name.as_deref(),
                    &config,
                    form.save_connection_checked(),
                ) {
                    show_feedback(&err, true);
                    return;
                }
                dialog_save.close();
                if let Some(cb) = on_save_cb.borrow_mut().take() {
                    cb(custom_name.as_deref(), config);
                }
            }
            Err(err) => show_feedback(&err, true),
        });
    }

    {
        let dialog_test = dialog.clone();
        let form = form.clone();
        let set_busy = set_busy.clone();
        let show_feedback = show_feedback.clone();
        let feedback_label = feedback_label.clone();
        let registry = registry.clone();

        test_btn.connect_clicked(move |_| {
            let (_, config) = match form.read_inputs() {
                Ok(parsed) => parsed,
                Err(err) => {
                    show_feedback(&err, true);
                    return;
                }
            };

            feedback_label.set_visible(false);
            set_busy(true, "Connect", "Testing…");

            let set_busy_done = set_busy.clone();
            let show_feedback_done = show_feedback.clone();
            spawn_connect_task(&dialog_test, registry.clone(), config, move |outcome| {
                set_busy_done(false, "Connect", "Test Connection");
                match outcome {
                    Ok(_) => show_feedback_done("Connection succeeded!", false),
                    Err(error) => show_feedback_done(&error.to_string(), true),
                }
            });
        });
    }

    let on_connected_cb = Rc::new(RefCell::new(Some(on_connected)));
    let attempt_connect = {
        let dialog = dialog.clone();
        let form = form.clone();
        let set_busy = set_busy.clone();
        let show_feedback = show_feedback.clone();
        let feedback_label = feedback_label.clone();
        let on_connected_cb = on_connected_cb.clone();
        let registry = registry.clone();

        Rc::new(move || {
            let (custom_name, config) = match form.read_inputs() {
                Ok(parsed) => parsed,
                Err(err) => {
                    show_feedback(&err, true);
                    return;
                }
            };

            feedback_label.set_visible(false);
            set_busy(true, "Connecting…", "Test Connection");

            let dialog_done = dialog.clone();
            let form_done = form.clone();
            let set_busy_done = set_busy.clone();
            let show_feedback_done = show_feedback.clone();
            let on_connected_done = on_connected_cb.clone();
            let cfg_done = config.clone();
            let remember_active = form.save_connection_checked();

            spawn_connect_task(&dialog, registry.clone(), config, move |res| match res {
                Ok(backend) => {
                    let _ =
                        form_done.sync_keyring(custom_name.as_deref(), &cfg_done, remember_active);
                    dialog_done.close();
                    if let Some(cb) = on_connected_done.borrow_mut().take() {
                        cb(PostgresDialogResult {
                            custom_name,
                            config: cfg_done,
                            backend,
                        });
                    }
                }
                Err(error) => {
                    set_busy_done(false, "Connect", "Test Connection");
                    show_feedback_done(&error.to_string(), true);
                }
            });
        })
    };

    form.connect_activate({
        let submit = attempt_connect.clone();
        move || submit()
    });
    {
        let submit = attempt_connect.clone();
        connect_btn.connect_clicked(move |_| submit());
    }
    {
        let dialog_cancel = dialog.clone();
        cancel_btn.connect_clicked(move |_| dialog_cancel.close());
    }

    let key_ctrl = gtk::EventControllerKey::new();
    {
        let dialog_esc = dialog.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                dialog_esc.close();
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
    }
    dialog.add_controller(key_ctrl);

    dialog.present();
    if initial.is_some() && form.password_entry.text().is_empty() {
        form.grab_default_focus(true);
    } else if initial.is_some() {
        connect_btn.grab_focus();
    } else {
        form.grab_default_focus(false);
    }
}
