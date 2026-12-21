use super::form::PostgresForm;
use super::sync_keyring_secret;
use crate::db::backend::ConnectionConfig;
use crate::db::postgres::tls::PgSslMode;
use gtk::gio;
use gtk::prelude::*;
use gtk::{Button, CheckButton, DropDown, Entry, FileDialog, FileFilter, Label, Window};
use std::rc::Rc;

pub(super) fn build_sync_tls(
    ssl_dropdown: &DropDown,
    ca_entry: &Entry,
    ca_browse_btn: &Button,
    remember_check: &CheckButton,
    note: &Label,
    keyring_available: bool,
) -> Rc<dyn Fn()> {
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
    sync_tls
}

pub(super) fn attach_form_signals(form: &PostgresForm, parent: &Window) {
    let remember_check = &form.remember_check;
    let ssl_dropdown = &form.ssl_dropdown;
    let ca_entry = &form.ca_entry;
    let ca_browse_btn = &form.ca_browse_btn;
    let sync_tls = &form.sync_tls;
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
}

impl PostgresForm {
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
