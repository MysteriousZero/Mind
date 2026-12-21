use crate::app::actions::connection_ops::ConnectionUiContext;
use crate::app::actions::transaction::confirm_if_in_transaction;
use crate::db::backend::ConnectionConfig;
use crate::db::connections::ConnectionProfile;
use crate::ui::dialogs::mongo_dialog::show_mongo_connection_dialog;
use crate::ui::dialogs::mysql_dialog::show_mysql_connection_dialog;
use crate::ui::dialogs::postgres_dialog::show_postgres_connection_dialog;

pub(super) fn open_pg_dialog(
    ctx: &ConnectionUiContext,
    original_key: Option<String>,
    initial_name: Option<String>,
    initial_cfg: Option<ConnectionConfig>,
    initial_error: Option<String>,
) {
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

pub(super) fn open_mysql_dialog(
    ctx: &ConnectionUiContext,
    original_key: Option<String>,
    initial_name: Option<String>,
    initial_cfg: Option<ConnectionConfig>,
    initial_error: Option<String>,
) {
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

pub(super) fn open_mongo_dialog(
    ctx: &ConnectionUiContext,
    original_key: Option<String>,
    initial_name: Option<String>,
    initial_cfg: Option<ConnectionConfig>,
    initial_error: Option<String>,
) {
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

pub(super) fn open_profile(ctx: &ConnectionUiContext, profile: &ConnectionProfile) {
    if profile.driver == "postgres" || profile.driver == "mysql" || profile.driver == "mongodb" {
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
                && let Ok(Some(password)) = crate::db::keyring::lookup_password(&profile.key, &user)
            {
                cfg = cfg.with_param("password", password);
                true
            } else {
                user.is_empty()
            }
        } else if !user.is_empty()
            && let Ok(Some(password)) = crate::db::keyring::lookup_password(&profile.key, &user)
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
                            ctx_done.activate_backend(Some(&profile_clone.name), &cfg, backend);
                            gtk::glib::ControlFlow::Break
                        }
                        Ok(Err(error)) => {
                            ctx_done.status.set_text("Connection failed");
                            match driver_owned.as_str() {
                                "mysql" => open_mysql_dialog(
                                    &ctx_done,
                                    Some(profile_clone.key.clone()),
                                    Some(profile_clone.name.clone()),
                                    Some(profile_clone.to_connection_config()),
                                    Some(error.to_string()),
                                ),
                                "mongodb" => open_mongo_dialog(
                                    &ctx_done,
                                    Some(profile_clone.key.clone()),
                                    Some(profile_clone.name.clone()),
                                    Some(profile_clone.to_connection_config()),
                                    Some(error.to_string()),
                                ),
                                _ => open_pg_dialog(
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
            "mysql" => open_mysql_dialog(
                ctx,
                Some(profile.key.clone()),
                Some(profile.name.clone()),
                Some(cfg),
                None,
            ),
            "mongodb" => open_mongo_dialog(
                ctx,
                Some(profile.key.clone()),
                Some(profile.name.clone()),
                Some(cfg),
                None,
            ),
            _ => open_pg_dialog(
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
