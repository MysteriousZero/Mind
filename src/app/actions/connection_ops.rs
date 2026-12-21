use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query::refresh_history_views;
use crate::app::actions::session_recovery::flush_editor_session;
use crate::app::actions::transaction::{confirm_if_in_transaction, sync_transaction_ui};
use crate::app::state::AppState;
use crate::db::backend::{ConnectionConfig, DatabaseBackend};
use crate::db::connections::ConnectionProfile;
use crate::services::query_service::DbSession;
use crate::services::sql::dialect::SqlDialect;
use crate::ui::components::status_bar::TransactionControls;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

const MAX_LISTED_CONNECTIONS: usize = 20;

type ConnectionsChangedCallback =
    Rc<RefCell<Option<Rc<dyn Fn(&[ConnectionProfile], Option<&str>)>>>>;

#[derive(Clone)]
pub struct ConnectionUiContext {
    pub window: ApplicationWindow,
    pub state: AppState,
    pub tx_controls: TransactionControls,
    pub connection_label: Label,
    pub status: Label,
    pub editor_panel: EditorPanel,
    pub results_panel: ResultsPanel,
    pub schema_panel: SchemaBrowserPanel,
    on_connections_changed: ConnectionsChangedCallback,
}

impl ConnectionUiContext {
    pub fn from_actions(ctx: &super::InstallActionsContext<'_>) -> Self {
        Self {
            window: ctx.window.clone(),
            state: ctx.state.clone(),
            tx_controls: ctx.tx_controls.clone(),
            connection_label: ctx.connection_label.clone(),
            status: ctx.status.clone(),
            editor_panel: ctx.editor_panel.clone(),
            results_panel: ctx.results_panel.clone(),
            schema_panel: ctx.schema_panel.clone(),
            on_connections_changed: Rc::new(RefCell::new(None)),
        }
    }

    pub fn set_on_connections_changed(
        &self,
        handler: impl Fn(&[ConnectionProfile], Option<&str>) + 'static,
    ) {
        *self.on_connections_changed.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn list_connections(&self) -> Vec<ConnectionProfile> {
        self.state
            .connections
            .borrow()
            .as_ref()
            .and_then(|store| store.list_connections(MAX_LISTED_CONNECTIONS).ok())
            .unwrap_or_default()
    }

    pub fn refresh_connections(&self) {
        let profiles = self.list_connections();

        self.editor_panel.set_recent_connections(&profiles);
        let active_key = self.state.connection_key.borrow().clone();
        if let Some(callback) = self.on_connections_changed.borrow().as_ref() {
            callback(&profiles, active_key.as_deref());
        }
    }

    pub fn set_pinned(&self, key: &str, pinned: bool) {
        if let Some(store) = self.state.connections.borrow().as_ref()
            && let Err(error) = store.set_pinned(key, pinned)
        {
            self.status
                .set_text(&format!("Failed to update pin: {error}"));
            return;
        }
        self.refresh_connections();
    }

    pub fn remove_connection(&self, key: &str) {
        if let Some(store) = self.state.connections.borrow().as_ref()
            && let Err(error) = store.remove_connection(key)
        {
            self.status
                .set_text(&format!("Failed to remove connection: {error}"));
            return;
        }
        let _ = crate::db::keyring::delete_passwords_for_connection(key);
        self.refresh_connections();
    }

    pub fn save_profile(
        &self,
        original_key: Option<&str>,
        custom_name: Option<&str>,
        config: &ConnectionConfig,
    ) {
        let Some(store) = self
            .state
            .connections
            .borrow()
            .as_ref()
            .map(|s| s.save_profile(original_key, custom_name, config))
        else {
            self.status.set_text("Connection store is unavailable.");
            return;
        };

        match store {
            Ok(saved) => {
                let active_matches = self
                    .state
                    .connection_key
                    .borrow()
                    .as_deref()
                    .is_some_and(|k| original_key == Some(k) || k == saved.key);
                if active_matches
                    && self.state.connection_key.borrow().as_deref() == Some(saved.key.as_str())
                {
                    self.connection_label.set_text(&saved.name);
                }
                self.status
                    .set_text(&format!("Saved connection profile \"{}\"", saved.name));
            }
            Err(error) => {
                self.status
                    .set_text(&format!("Failed to save profile: {error}"));
            }
        }
        self.refresh_connections();
    }

    pub fn open_sqlite_path(&self, path: &Path, create_new: bool) {
        if create_new && path.exists() {
            self.status
                .set_text("That file already exists. Choose another filename.");
            return;
        }
        if !create_new && !path.is_file() {
            self.status
                .set_text("Database file no longer exists on disk.");
            self.refresh_connections();
            return;
        }

        let key = path.to_string_lossy().to_string();
        if !create_new && self.state.connection_key.borrow().as_deref() == Some(key.as_str()) {
            self.status.set_text("Already connected to this database");
            return;
        }

        let ctx_switch = self.clone();
        let target_path = path.to_path_buf();
        confirm_if_in_transaction(&self.window, &self.state, &self.status, move || {
            ctx_switch.open_sqlite_path_confirmed(&target_path, create_new);
        });
    }

    fn open_sqlite_path_confirmed(&self, path: &Path, _create_new: bool) {
        let config = ConnectionConfig::sqlite(path);
        let backend = match self.state.driver_registry.connect(&config) {
            Ok(backend) => backend,
            Err(error) => {
                self.status
                    .set_text(&format!("Database connection failed: {error}"));
                return;
            }
        };

        self.activate_backend(None, &config, backend);
    }

    pub fn activate_backend(
        &self,
        custom_name: Option<&str>,
        config: &ConnectionConfig,
        backend: Box<dyn DatabaseBackend>,
    ) {
        self.activate_backend_with_save(custom_name, config, backend, true);
    }

    pub fn activate_backend_with_save(
        &self,
        custom_name: Option<&str>,
        config: &ConnectionConfig,
        backend: Box<dyn DatabaseBackend>,
        save_connection: bool,
    ) {
        let key = config.connection_key();
        let mut display_name = custom_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| config.display_name());

        // Persist the outgoing database's editor tabs before switching workspaces.
        flush_editor_session(&self.state, &self.editor_panel);

        self.results_panel.clear();
        self.editor_panel.set_schema(None);
        self.editor_panel
            .set_dialect(SqlDialect::from_driver_id(backend.driver_id()));

        let driver_label = match backend.driver_id() {
            "postgres" => "PostgreSQL database connected",
            "mysql" => "MySQL database connected",
            "mongodb" => "MongoDB database connected",
            _ => "SQLite database connected",
        };
        let new_session = DbSession::start(backend);
        let caps = new_session.capabilities();
        {
            let win_tx = self.window.clone();
            let tx_controls = self.tx_controls.clone();
            let state_ref = self.state.clone();
            new_session.set_on_transaction_changed(move |in_tx| {
                sync_transaction_ui(
                    &win_tx,
                    &tx_controls,
                    state_ref.capabilities(),
                    state_ref.busy.get(),
                    in_tx,
                );
            });
        }
        *self.state.session.borrow_mut() = Some(new_session);
        *self.state.connection_key.borrow_mut() = Some(key.clone());
        sync_transaction_ui(&self.window, &self.tx_controls, Some(caps), true, false);

        if save_connection && let Some(store) = self.state.connections.borrow().as_ref() {
            match store.record_connection_with_name(config, custom_name) {
                Ok(saved) => display_name = saved.name,
                Err(error) => eprintln!("Failed to record opened connection: {error}"),
            }
        }

        refresh_history_views(
            &self.state.history,
            &self.state.connection_key,
            &self.results_panel,
        );
        self.refresh_connections();

        self.editor_panel.set_connected(true);
        let saved_tabs = self
            .state
            .editor_session
            .borrow()
            .as_ref()
            .and_then(|store| store.load_tabs(&key).ok())
            .unwrap_or_default();
        self.editor_panel.restore_tabs(&saved_tabs);
        if let Some(store) = self.state.editor_session.borrow().as_ref()
            && let Err(error) = store.set_last_connection_key(Some(&key))
        {
            eprintln!("Failed to record active workspace session: {error}");
        }

        self.connection_label.set_text(&display_name);
        self.connection_label.remove_css_class("dim-label");
        self.status.set_text("Loading schema…");

        self.state.busy.set(true);
        sync_execution_actions(&self.window, Some(caps), true, self.state.has_tabs.get());

        let ctx = self.clone();
        if let Some(active_session) = self.state.session.borrow().as_ref() {
            active_session.load_schema(move |schema_result| {
                ctx.state.busy.set(false);

                sync_execution_actions(
                    &ctx.window,
                    ctx.state.capabilities(),
                    false,
                    ctx.state.has_tabs.get(),
                );

                match schema_result {
                    Ok(snapshot) => {
                        ctx.schema_panel.refresh(&snapshot);
                        ctx.editor_panel.set_schema(Some(&snapshot));
                        ctx.editor_panel.revalidate_all_tabs();

                        ctx.status.set_text(driver_label);
                    }
                    Err(error) => {
                        ctx.status
                            .set_text(&format!("Connected, but schema refresh failed: {error}"));
                    }
                }
            });
        }
    }

    pub fn close_database(&self) {
        flush_editor_session(&self.state, &self.editor_panel);
        if let Some(store) = self.state.editor_session.borrow().as_ref()
            && let Err(error) = store.set_last_connection_key(None)
        {
            eprintln!("Failed to clear active workspace session: {error}");
        }

        *self.state.session.borrow_mut() = None;
        *self.state.connection_key.borrow_mut() = None;
        self.state.busy.set(false);
        self.editor_panel.set_connected(false);
        self.editor_panel.set_schema(None);
        self.editor_panel.set_dialect(SqlDialect::default());
        self.editor_panel.close_all_tabs();
        self.schema_panel.clear();
        self.results_panel.clear();
        refresh_history_views(
            &self.state.history,
            &self.state.connection_key,
            &self.results_panel,
        );
        self.refresh_connections();
        self.connection_label.set_text("No connection");
        self.connection_label.add_css_class("dim-label");
        self.status.set_text("No database connected");
        sync_execution_actions(&self.window, None, false, self.state.has_tabs.get());
        sync_transaction_ui(&self.window, &self.tx_controls, None, false, false);
    }
}
