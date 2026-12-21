use gtk::ApplicationWindow;
use gtk::gio;
use gtk::prelude::*;

use crate::app::actions::connection_ops::ConnectionUiContext;
use crate::app::actions::transaction::confirm_if_in_transaction;
use crate::db::backend::BackendCapabilities;
use crate::db::connections::ConnectionProfile;
use crate::ui::components::connection_switcher::ConnectionSwitcher;
use crate::ui::dialogs::connect_dialog::show_connect_dialog;
use crate::ui::dialogs::mongo_dialog::show_mongo_connection_dialog;
use crate::ui::dialogs::mongo_manage_dialog::show_mongo_manage_dialog;
use crate::ui::dialogs::mysql_dialog::show_mysql_connection_dialog;
use crate::ui::dialogs::open_dialog::show_open_connection_dialog;
use crate::ui::dialogs::postgres_dialog::show_postgres_connection_dialog;
use crate::ui::dialogs::profile_dialog::show_sqlite_profile_dialog;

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

pub fn install(actions_ctx: &super::InstallActionsContext<'_>) {
    let window = actions_ctx.window;
    let state = actions_ctx.state;
    let editor_panel = actions_ctx.editor_panel;
    let ctx = ConnectionUiContext::from_actions(actions_ctx);

    let switcher = ConnectionSwitcher::build_and_attach(actions_ctx.connection_button);
    {
        let switcher_for_update = switcher.clone();
        ctx.set_on_connections_changed(move |profiles, active_key| {
            switcher_for_update.refresh(profiles, active_key);
        });
    }
    let open_pg_dialog = {
        move |ctx: &ConnectionUiContext,
              original_key: Option<String>,
              initial_name: Option<String>,
              initial_cfg,
              initial_error: Option<String>| {
            let ctx_save = ctx.clone();
            let ctx_conn = ctx.clone();
            let orig_for_save = original_key.clone();
            let registry = ctx.state.driver_registry.clone();

            show_postgres_connection_dialog(
                &ctx.window,
                initial_name.as_deref(),
                initial_cfg,
                initial_error.as_deref(),
                registry,
                move |custom_name, cfg| {
                    ctx_save.save_profile(orig_for_save.as_deref(), custom_name, &cfg);
                },
                move |res| {
                    let ctx_switch = ctx_conn.clone();
                    confirm_if_in_transaction(
                        &ctx_conn.window,
                        &ctx_conn.state,
                        &ctx_conn.status,
                        move || {
                            ctx_switch.activate_backend(
                                res.custom_name.as_deref(),
                                &res.config,
                                res.backend,
                            );
                        },
                    );
                },
            );
        }
    };

    let open_mysql_dialog = {
        move |ctx: &ConnectionUiContext,
              original_key: Option<String>,
              initial_name: Option<String>,
              initial_cfg,
              initial_error: Option<String>| {
            let ctx_save = ctx.clone();
            let ctx_conn = ctx.clone();
            let orig_for_save = original_key.clone();
            let registry = ctx.state.driver_registry.clone();

            show_mysql_connection_dialog(
                &ctx.window,
                initial_name.as_deref(),
                initial_cfg,
                initial_error.as_deref(),
                registry,
                move |custom_name, cfg| {
                    ctx_save.save_profile(orig_for_save.as_deref(), custom_name, &cfg);
                },
                move |res| {
                    let ctx_switch = ctx_conn.clone();
                    confirm_if_in_transaction(
                        &ctx_conn.window,
                        &ctx_conn.state,
                        &ctx_conn.status,
                        move || {
                            ctx_switch.activate_backend(
                                res.custom_name.as_deref(),
                                &res.config,
                                res.backend,
                            );
                        },
                    );
                },
            );
        }
    };

    let open_mongo_dialog = {
        move |ctx: &ConnectionUiContext,
              original_key: Option<String>,
              initial_name: Option<String>,
              initial_cfg,
              initial_error: Option<String>| {
            let ctx_save = ctx.clone();
            let ctx_conn = ctx.clone();
            let orig_for_save = original_key.clone();
            let registry = ctx.state.driver_registry.clone();

            show_mongo_connection_dialog(
                &ctx.window,
                initial_name.as_deref(),
                initial_cfg,
                initial_error.as_deref(),
                registry,
                move |custom_name, cfg| {
                    ctx_save.save_profile(orig_for_save.as_deref(), custom_name, &cfg);
                },
                move |res, save_conn| {
                    let ctx_switch = ctx_conn.clone();
                    confirm_if_in_transaction(
                        &ctx_conn.window,
                        &ctx_conn.state,
                        &ctx_conn.status,
                        move || {
                            ctx_switch.activate_backend_with_save(
                                res.custom_name.as_deref(),
                                &res.config,
                                res.backend,
                                save_conn,
                            );
                        },
                    );
                },
            );
        }
    };

    let open_profile = {
        let open_pg = open_pg_dialog;
        let open_mysql = open_mysql_dialog;
        let open_mongo = open_mongo_dialog;
        move |ctx: &ConnectionUiContext, profile: &ConnectionProfile| {
            if profile.driver == "postgres"
                || profile.driver == "mysql"
                || profile.driver == "mongodb"
            {
                let driver = profile.driver.as_str();
                let driver_label = match driver {
                    "mysql" => "MySQL",
                    "mongodb" => "MongoDB",
                    _ => "PostgreSQL",
                };
                let mut cfg = profile.to_connection_config();
                let user = cfg.param("user").map(str::trim).unwrap_or("").to_string();
                let can_auto_connect = if driver == "mongodb" {
                    if !user.is_empty()
                        && let Ok(Some(password)) =
                            crate::db::keyring::lookup_password(&profile.key, &user)
                    {
                        cfg = cfg.with_param("password", password);
                        true
                    } else {
                        user.is_empty()
                    }
                } else if !user.is_empty()
                    && let Ok(Some(password)) =
                        crate::db::keyring::lookup_password(&profile.key, &user)
                {
                    cfg = cfg.with_param("password", password);
                    true
                } else {
                    false
                };

                if can_auto_connect {
                    let ctx_switch = ctx.clone();
                    let profile_clone = profile.clone();
                    let driver_owned = driver.to_string();
                    confirm_if_in_transaction(&ctx.window, &ctx.state, &ctx.status, move || {
                        ctx_switch
                            .status
                            .set_text(&format!("Connecting to {driver_label}…"));
                        let registry = ctx_switch.state.driver_registry.clone();
                        let cfg_thread = cfg.clone();
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(registry.connect(&cfg_thread));
                        });

                        let ctx_done = ctx_switch.clone();
                        gtk::glib::timeout_add_local(
                            std::time::Duration::from_millis(25),
                            move || match rx.try_recv() {
                                Ok(Ok(backend)) => {
                                    ctx_done.activate_backend(
                                        Some(&profile_clone.name),
                                        &cfg,
                                        backend,
                                    );
                                    gtk::glib::ControlFlow::Break
                                }
                                Ok(Err(error)) => {
                                    ctx_done.status.set_text("Connection failed");
                                    match driver_owned.as_str() {
                                        "mysql" => open_mysql(
                                            &ctx_done,
                                            Some(profile_clone.key.clone()),
                                            Some(profile_clone.name.clone()),
                                            Some(profile_clone.to_connection_config()),
                                            Some(error.to_string()),
                                        ),
                                        "mongodb" => open_mongo(
                                            &ctx_done,
                                            Some(profile_clone.key.clone()),
                                            Some(profile_clone.name.clone()),
                                            Some(profile_clone.to_connection_config()),
                                            Some(error.to_string()),
                                        ),
                                        _ => open_pg(
                                            &ctx_done,
                                            Some(profile_clone.key.clone()),
                                            Some(profile_clone.name.clone()),
                                            Some(profile_clone.to_connection_config()),
                                            Some(error.to_string()),
                                        ),
                                    }
                                    gtk::glib::ControlFlow::Break
                                }
                                Err(std::sync::mpsc::TryRecvError::Empty) => {
                                    gtk::glib::ControlFlow::Continue
                                }
                                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                    ctx_done.status.set_text("Connection failed");
                                    gtk::glib::ControlFlow::Break
                                }
                            },
                        );
                    });
                    return;
                }

                match driver {
                    "mysql" => open_mysql(
                        ctx,
                        Some(profile.key.clone()),
                        Some(profile.name.clone()),
                        Some(cfg),
                        None,
                    ),
                    "mongodb" => open_mongo(
                        ctx,
                        Some(profile.key.clone()),
                        Some(profile.name.clone()),
                        Some(cfg),
                        None,
                    ),
                    _ => open_pg(
                        ctx,
                        Some(profile.key.clone()),
                        Some(profile.name.clone()),
                        Some(cfg),
                        None,
                    ),
                }
            } else {
                ctx.open_sqlite_path(std::path::Path::new(&profile.path), false);
            }
        }
    };

    {
        let ctx_for_select = ctx.clone();
        switcher.set_on_select(move |profile| {
            open_profile(&ctx_for_select, profile);
        });
    }
    {
        let ctx_for_edit = ctx.clone();
        let open_pg = open_pg_dialog;
        let open_mysql = open_mysql_dialog;
        let open_mongo = open_mongo_dialog;
        switcher.set_on_edit(move |profile| {
            if profile.driver == "postgres" {
                open_pg(
                    &ctx_for_edit,
                    Some(profile.key.clone()),
                    Some(profile.name.clone()),
                    Some(profile.to_connection_config()),
                    None,
                );
            } else if profile.driver == "mysql" {
                open_mysql(
                    &ctx_for_edit,
                    Some(profile.key.clone()),
                    Some(profile.name.clone()),
                    Some(profile.to_connection_config()),
                    None,
                );
            } else if profile.driver == "mongodb" {
                open_mongo(
                    &ctx_for_edit,
                    Some(profile.key.clone()),
                    Some(profile.name.clone()),
                    Some(profile.to_connection_config()),
                    None,
                );
            } else {
                let ctx_save = ctx_for_edit.clone();
                let original_key = profile.key.clone();
                show_sqlite_profile_dialog(
                    &ctx_for_edit.window,
                    profile.clone(),
                    move |name, cfg| {
                        ctx_save.save_profile(Some(&original_key), name, &cfg);
                    },
                );
            }
        });
    }
    {
        let ctx_for_pin = ctx.clone();
        switcher.set_on_toggle_pin(move |key, pinned| {
            ctx_for_pin.set_pinned(key, pinned);
        });
    }
    {
        let ctx_for_remove = ctx.clone();
        switcher.set_on_remove(move |key| {
            ctx_for_remove.remove_connection(key);
        });
    }
    {
        let ctx_for_welcome = ctx.clone();
        editor_panel.set_on_open_recent(move |profile| {
            open_profile(&ctx_for_welcome, profile);
        });
    }

    // Open a recent file or saved server.
    {
        let open_action = gio::SimpleAction::new("open-connection", None);
        let ctx_for_open = ctx.clone();
        open_action.connect_activate(move |_, _| {
            let ctx_selected = ctx_for_open.clone();
            let active_key = ctx_for_open.state.connection_key.borrow().clone();
            show_open_connection_dialog(
                &ctx_for_open.window,
                ctx_for_open.list_connections(),
                active_key,
                move |profile| {
                    open_profile(&ctx_selected, &profile);
                },
            );
        });
        window.add_action(&open_action);
    }

    // Connect to a SQLite or PostgreSQL database.
    {
        let connect_action = gio::SimpleAction::new("connect-database", None);
        let ctx_for_connect = ctx.clone();
        connect_action.connect_activate(move |_, _| {
            let ctx_sqlite = ctx_for_connect.clone();
            let ctx_pg = ctx_for_connect.clone();
            let registry = ctx_for_connect.state.driver_registry.clone();
            show_connect_dialog(
                &ctx_for_connect.window,
                registry,
                move |path, create_new| {
                    ctx_sqlite.open_sqlite_path(&path, create_new);
                },
                move |res, save_conn| {
                    let ctx_switch = ctx_pg.clone();
                    confirm_if_in_transaction(
                        &ctx_pg.window,
                        &ctx_pg.state,
                        &ctx_pg.status,
                        move || {
                            ctx_switch.activate_backend_with_save(
                                res.custom_name.as_deref(),
                                &res.config,
                                res.backend,
                                save_conn,
                            );
                        },
                    );
                },
                {
                    let ctx_mysql = ctx_for_connect.clone();
                    move |res, save_conn| {
                        let ctx_switch = ctx_mysql.clone();
                        confirm_if_in_transaction(
                            &ctx_mysql.window,
                            &ctx_mysql.state,
                            &ctx_mysql.status,
                            move || {
                                ctx_switch.activate_backend_with_save(
                                    res.custom_name.as_deref(),
                                    &res.config,
                                    res.backend,
                                    save_conn,
                                );
                            },
                        );
                    }
                },
                {
                    let ctx_mongo = ctx_for_connect.clone();
                    move |res, save_conn| {
                        let ctx_switch = ctx_mongo.clone();
                        confirm_if_in_transaction(
                            &ctx_mongo.window,
                            &ctx_mongo.state,
                            &ctx_mongo.status,
                            move || {
                                ctx_switch.activate_backend_with_save(
                                    res.custom_name.as_deref(),
                                    &res.config,
                                    res.backend,
                                    save_conn,
                                );
                            },
                        );
                    }
                },
            );
        });
        window.add_action(&connect_action);
    }

    // Close active database.
    {
        let close_action = gio::SimpleAction::new("close-database", None);
        close_action.set_enabled(false);
        let ctx_for_close = ctx.clone();
        close_action.connect_activate(move |_, _| {
            let ctx_confirm = ctx_for_close.clone();
            confirm_if_in_transaction(
                &ctx_for_close.window,
                &ctx_for_close.state,
                &ctx_for_close.status,
                move || {
                    ctx_confirm.close_database();
                },
            );
        });
        window.add_action(&close_action);
    }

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
                open_profile(&ctx, &profile);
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
