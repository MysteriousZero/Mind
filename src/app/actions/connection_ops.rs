use crate::app::actions::transaction::confirm_if_in_transaction;
use crate::app::state::AppState;
use crate::db::backend::ConnectionConfig;
use crate::db::connections::ConnectionProfile;
use crate::ui::components::status_bar::TransactionControls;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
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
        self.open_sqlite_path_with_name(None, path, create_new);
    }

    pub fn open_sqlite_path_with_name(
        &self,
        custom_name: Option<&str>,
        path: &Path,
        create_new: bool,
    ) {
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
        let owned_name = custom_name.map(str::to_string);
        confirm_if_in_transaction(&self.window, &self.state, &self.status, move || {
            ctx_switch.open_sqlite_path_confirmed(owned_name.as_deref(), &target_path, create_new);
        });
    }

    pub(super) fn open_sqlite_path_confirmed(
        &self,
        custom_name: Option<&str>,
        path: &Path,
        _create_new: bool,
    ) {
        let config = ConnectionConfig::sqlite(path);
        let backend = match self.state.driver_registry.connect(&config) {
            Ok(backend) => backend,
            Err(error) => {
                self.status
                    .set_text(&format!("Database connection failed: {error}"));
                return;
            }
        };

        self.activate_backend(custom_name, &config, backend);
    }
}
