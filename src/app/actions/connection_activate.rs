use super::connection_ops::ConnectionUiContext;
use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query::refresh_history_views;
use crate::app::actions::session_recovery::flush_editor_session;
use crate::app::actions::transaction::sync_transaction_ui;
use crate::db::backend::{ConnectionConfig, DatabaseBackend};
use crate::services::query_service::DbSession;
use gtk::prelude::*;

impl ConnectionUiContext {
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
        self.editor_panel.set_driver_id(backend.driver_id());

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
        self.editor_panel.set_driver_id("sqlite");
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
