use super::database_dialogs::open_profile;
use crate::app::actions::InstallActionsContext;
use crate::app::actions::connection_ops::ConnectionUiContext;
use crate::db::backend::BackendCapabilities;
use crate::ui::dialogs::mongo_manage_dialog::show_mongo_manage_dialog;
use gtk::ApplicationWindow;
use gtk::gio;
use gtk::prelude::*;

pub fn sync_execution_actions(
    window: &ApplicationWindow,
    capabilities: Option<BackendCapabilities>,
    running: bool,
    has_tabs: bool,
) {
    let set_enabled = |name: &str, enabled: bool| {
        if let Some(action) = window
            .lookup_action(name)
            .and_downcast::<gio::SimpleAction>()
        {
            action.set_enabled(enabled);
        }
    };

    let connected = capabilities.is_some();
    let cap = capabilities.unwrap_or_default();

    set_enabled("close-database", connected);
    set_enabled("show-erd", connected);
    set_enabled(
        "db-integrity-check",
        connected && cap.integrity_check && !running,
    );
    set_enabled(
        "db-quick-check",
        connected && cap.integrity_check && !running,
    );
    set_enabled(
        "db-foreign-key-check",
        connected && cap.foreign_key_check && !running,
    );
    set_enabled("db-analyze", connected && cap.maintenance && !running);
    set_enabled("db-vacuum", connected && cap.maintenance && !running);
    set_enabled(
        "db-vacuum-analyze",
        connected && cap.maintenance && !running,
    );
    set_enabled("db-reindex", connected && cap.maintenance && !running);
    set_enabled(
        "db-refresh-matview",
        connected && cap.materialized_views && !running,
    );
    set_enabled(
        "db-inspect-size",
        connected && cap.relation_sizes && !running,
    );
    set_enabled(
        "db-inspect-relations",
        connected && cap.relation_sizes && !running,
    );
    set_enabled(
        "db-inspect-activity",
        connected && cap.activity_monitoring && !running,
    );
    set_enabled(
        "db-inspect-idle-tx",
        connected && cap.activity_monitoring && !running,
    );
    set_enabled(
        "db-inspect-locks",
        connected && cap.activity_monitoring && !running,
    );
    set_enabled(
        "db-inspect-table-scans",
        connected && cap.activity_monitoring && !running,
    );
    set_enabled(
        "db-inspect-index-usage",
        connected && cap.activity_monitoring && !running,
    );
    set_enabled(
        "db-inspect-unused-indexes",
        connected && cap.activity_monitoring && !running,
    );
    set_enabled("db-backup", connected && cap.backup_restore && !running);
    set_enabled("db-restore", connected && cap.backup_restore && !running);
    set_enabled("db-import-csv", connected && cap.csv_import && !running);
    set_enabled("mongo-manage", connected && !running);
    set_enabled("run-query", connected && !running && has_tabs);
    set_enabled("run-all-queries", connected && !running && has_tabs);
    set_enabled(
        "explain-query",
        connected && cap.explain_plan && !running && has_tabs,
    );
    set_enabled("stop-query", connected && cap.query_cancellation && running);
    set_enabled("format-sql", has_tabs);
    set_enabled("find", has_tabs);
    set_enabled("replace", has_tabs);
    set_enabled("go-to-definition", has_tabs);
    set_enabled("save-query", connected && has_tabs);
    set_enabled("close-query-tab", has_tabs);
    if !connected || !cap.transactions || running {
        set_enabled("tx-begin", false);
        set_enabled("tx-commit", false);
        set_enabled("tx-rollback", false);
    }
}

pub(super) fn install_mongo_manage_and_recovery(
    actions_ctx: &InstallActionsContext<'_>,
    ctx: &ConnectionUiContext,
) {
    let window = actions_ctx.window;
    let state = actions_ctx.state;
    let editor_panel = actions_ctx.editor_panel;
    // MongoDB collection & index management.
    {
        let mongo_manage_action = gio::SimpleAction::new("mongo-manage", None);
        mongo_manage_action.set_enabled(false);
        let win_m = window.clone();
        let state_m = state.clone();
        let status_m = actions_ctx.status.clone();
        let schema_m = actions_ctx.schema_panel.clone();
        let editor_m = editor_panel.clone();
        let results_m = actions_ctx.results_panel.clone();
        mongo_manage_action.connect_activate(move |_, _| {
            let is_mongo = state_m
                .session
                .borrow()
                .as_ref()
                .is_some_and(|s| s.driver_id() == "mongodb");
            if !is_mongo {
                status_m.set_text("Connect to a MongoDB database to manage collections.");
                return;
            }
            let opened_key = state_m.connection_key.borrow().clone();
            let win_run = win_m.clone();
            let state_run = state_m.clone();
            let status_run = status_m.clone();
            let schema_run = schema_m.clone();
            let editor_run = editor_m.clone();
            let results_run = results_m.clone();
            show_mongo_manage_dialog(&win_m, move |cmd| {
                let session_borrow = state_run.session.borrow();
                let current_driver = session_borrow.as_ref().map(|s| s.driver_id());
                let current_key = state_run.connection_key.borrow();
                if let Err(msg) = verify_same_mongo_connection(
                    opened_key.as_deref(),
                    current_key.as_deref(),
                    current_driver,
                ) {
                    status_run.set_text(msg);
                    return;
                }
                let Some(session) = session_borrow.as_ref() else {
                    return;
                };
                state_run.busy.set(true);
                sync_execution_actions(
                    &win_run,
                    Some(session.capabilities()),
                    true,
                    state_run.has_tabs.get(),
                );
                status_run.set_text("Running MongoDB management command…");

                let win_done = win_run.clone();
                let state_done = state_run.clone();
                let status_done = status_run.clone();
                let schema_done = schema_run.clone();
                let editor_done = editor_run.clone();
                let results_done = results_run.clone();
                session.execute_single(cmd, move |outcome| {
                    state_done.busy.set(false);
                    let caps = state_done
                        .session
                        .borrow()
                        .as_ref()
                        .map(|s| s.capabilities());
                    sync_execution_actions(&win_done, caps, false, state_done.has_tabs.get());
                    match outcome {
                        Ok(res) => {
                            results_done.show_query_result(
                                &res.result,
                                "MongoDB management operation completed",
                            );
                            if let Ok(snapshot) = res.schema {
                                schema_done.refresh(&snapshot);
                                editor_done.set_schema(Some(&snapshot));
                            }
                            status_done.set_text("MongoDB management operation completed");
                        }
                        Err(err) => {
                            status_done.set_text(&format!("MongoDB operation failed: {err}"));
                        }
                    }
                });
            });
        });
        window.add_action(&mongo_manage_action);
    }

    ctx.refresh_connections();

    // Recover the previous database workspace if enabled in preferences and exited while connected.
    if state.preferences.borrow().restore_last_workspace {
        let last_key = state
            .editor_session
            .borrow()
            .as_ref()
            .and_then(|store| store.last_connection_key().ok().flatten());
        if let Some(key_str) = last_key {
            let saved_profile = state
                .connections
                .borrow()
                .as_ref()
                .and_then(|store| store.get_connection(&key_str).ok().flatten());
            if let Some(profile) = saved_profile
                && (profile.driver == "postgres"
                    || profile.driver == "mysql"
                    || profile.driver == "mongodb")
            {
                open_profile(ctx, &profile);
            } else {
                let path = std::path::Path::new(&key_str);
                if path.is_file() {
                    ctx.open_sqlite_path(path, false);
                } else if let Some(store) = state.editor_session.borrow().as_ref() {
                    let _ = store.set_last_connection_key(None);
                }
            }
        }
    }
}

fn verify_same_mongo_connection(
    opened_key: Option<&str>,
    current_key: Option<&str>,
    current_driver: Option<&str>,
) -> Result<(), &'static str> {
    if current_driver != Some("mongodb") {
        return Err("No active MongoDB connection.");
    }
    if opened_key.is_none() || opened_key != current_key {
        return Err(
            "Active MongoDB connection changed while the management dialog was open; operation cancelled.",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::verify_same_mongo_connection;

    #[test]
    fn rejects_mongo_manage_command_when_connection_changes() {
        assert!(
            verify_same_mongo_connection(
                Some("mongodb://host1/db1"),
                Some("mongodb://host1/db1"),
                Some("mongodb")
            )
            .is_ok()
        );
        assert!(
            verify_same_mongo_connection(
                Some("mongodb://host1/db1"),
                Some("mongodb://host1/db2"),
                Some("mongodb")
            )
            .is_err()
        );
        assert!(
            verify_same_mongo_connection(
                Some("mongodb://host1/db1"),
                Some("postgres://host1/db1"),
                Some("postgres")
            )
            .is_err()
        );
        assert!(verify_same_mongo_connection(Some("mongodb://host1/db1"), None, None).is_err());
    }
}
