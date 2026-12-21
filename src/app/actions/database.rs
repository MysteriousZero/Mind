use super::database_actions::install_mongo_manage_and_recovery;
pub use super::database_actions::sync_execution_actions;
use super::database_dialogs::{open_mongo_dialog, open_mysql_dialog, open_pg_dialog, open_profile};
use crate::app::actions::connection_ops::ConnectionUiContext;
use crate::app::actions::transaction::confirm_if_in_transaction;
use crate::ui::components::connection_switcher::ConnectionSwitcher;
use crate::ui::dialogs::connect_dialog::show_connect_dialog;
use crate::ui::dialogs::open_dialog::show_open_connection_dialog;
use crate::ui::dialogs::profile_dialog::show_sqlite_profile_dialog;
use gtk::gio;
use gtk::prelude::*;

pub fn install(actions_ctx: &super::InstallActionsContext<'_>) {
    let window = actions_ctx.window;
    let editor_panel = actions_ctx.editor_panel;
    let ctx = ConnectionUiContext::from_actions(actions_ctx);

    let switcher = ConnectionSwitcher::build_and_attach(actions_ctx.connection_button);
    {
        let switcher_for_update = switcher.clone();
        ctx.set_on_connections_changed(move |profiles, active_key| {
            switcher_for_update.refresh(profiles, active_key);
        });
    }
    {
        let ctx_for_select = ctx.clone();
        switcher.set_on_select(move |profile| {
            open_profile(&ctx_for_select, profile);
        });
    }
    {
        let ctx_for_edit = ctx.clone();
        switcher.set_on_edit(move |profile| {
            if profile.driver == "postgres" {
                open_pg_dialog(
                    &ctx_for_edit,
                    Some(profile.key.clone()),
                    Some(profile.name.clone()),
                    Some(profile.to_connection_config()),
                    None,
                );
            } else if profile.driver == "mysql" {
                open_mysql_dialog(
                    &ctx_for_edit,
                    Some(profile.key.clone()),
                    Some(profile.name.clone()),
                    Some(profile.to_connection_config()),
                    None,
                );
            } else if profile.driver == "mongodb" {
                open_mongo_dialog(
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
                move |custom_name, path, create_new| {
                    ctx_sqlite.open_sqlite_path_with_name(
                        custom_name.as_deref(),
                        &path,
                        create_new,
                    );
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
    install_mongo_manage_and_recovery(actions_ctx, &ctx);
}
