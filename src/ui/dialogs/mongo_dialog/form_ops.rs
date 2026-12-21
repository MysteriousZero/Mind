use super::form::MongoForm;
use super::keyring::{cleanup_replaced_mongo_secret, sync_mongo_keyring_secret};
use crate::db::backend::ConnectionConfig;
use crate::db::mongodb::{MongoTlsMode, tls::uri_specifies_tls};
use gtk::prelude::*;

impl MongoForm {
    pub(crate) fn read_inputs(&self) -> Result<(Option<String>, ConnectionConfig), String> {
        let uri = self.uri_entry.text().trim().to_string();
        let host = self.host_entry.text().trim().to_string();
        let port = self.port_entry.text().trim().to_string();
        let db = self.db_entry.text().trim().to_string();
        let user = self.user_entry.text().trim().to_string();
        let auth_source = self.auth_source_entry.text().trim().to_string();

        if uri.is_empty() && host.is_empty() {
            return Err("Host (or Connection URI) is required.".into());
        }
        let port_num = if port.is_empty() {
            27017
        } else {
            let p = port
                .parse::<u16>()
                .map_err(|_| "Port must be a number between 1 and 65535.".to_string())?;
            if p == 0 {
                return Err("Port must be a number between 1 and 65535.".into());
            }
            p
        };

        let ssl_mode = MongoTlsMode::from_index(self.ssl_dropdown.selected());
        let ca = self.ca_entry.text().trim().to_string();
        let name = self.name_entry.text().trim().to_string();

        let mut cfg = ConnectionConfig::new("mongodb")
            .with_param("host", if host.is_empty() { "localhost" } else { &host })
            .with_param("port", port_num.to_string());
        if self.user_touched_ssl.get() || uri.is_empty() || !uri_specifies_tls(&uri) {
            cfg = cfg.with_param("sslmode", ssl_mode.as_str());
        }
        if !uri.is_empty() {
            cfg = cfg.with_param("uri", uri);
        }
        if !user.is_empty() {
            cfg = cfg.with_param("user", user);
        }
        let password = self.password_entry.text();
        if !password.is_empty() {
            cfg = cfg.with_param("password", password);
        }
        if !db.is_empty() {
            cfg = cfg.with_param("database", db);
        }
        if !auth_source.is_empty() {
            cfg = cfg.with_param("authSource", auth_source);
        }
        if !ca.is_empty() {
            cfg = cfg.with_param("sslrootcert", ca);
        }
        Ok(((!name.is_empty()).then_some(name), cfg))
    }

    pub(crate) fn save_connection_checked(&self) -> bool {
        self.remember_check.is_active()
    }

    pub(crate) fn set_sensitive(&self, sensitive: bool) {
        self.widget.set_sensitive(sensitive);
        if sensitive {
            (self.sync_tls)();
        }
    }

    pub(crate) fn sync_keyring(
        &self,
        name: Option<&str>,
        config: &ConnectionConfig,
        remember: bool,
    ) -> Result<(), String> {
        if !self.keyring_available {
            return Ok(());
        }
        sync_mongo_keyring_secret(remember, self.has_stored_secret.get(), name, config)
    }

    pub(crate) fn cleanup_replaced_secret(
        &self,
        new_config: &ConnectionConfig,
    ) -> Result<(), String> {
        if !self.keyring_available {
            return Ok(());
        }
        cleanup_replaced_mongo_secret(
            self.original_key.as_deref(),
            self.original_user.as_deref(),
            new_config,
        )
    }

    pub(crate) fn connect_activate(&self, on_submit: impl Fn() + Clone + 'static) {
        for entry in [
            &self.name_entry,
            &self.host_entry,
            &self.port_entry,
            &self.db_entry,
            &self.user_entry,
            &self.auth_source_entry,
            &self.ca_entry,
            &self.uri_entry,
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
