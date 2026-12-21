use crate::db::registry::DriverRegistry;
use crate::ui::dialogs::mongo_dialog::MongoForm;
use crate::ui::dialogs::mysql_dialog::MysqlForm;
use crate::ui::dialogs::postgres_dialog::{PostgresDialogResult, PostgresForm, spawn_connect_task};
use gtk::prelude::*;
use gtk::{Button, Entry, Label, ToggleButton, Window};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

pub(super) type FeedbackFn = Rc<dyn Fn(&str, bool)>;
pub(super) type SqliteCallbackCell =
    Rc<RefCell<Option<Box<dyn FnOnce(Option<String>, PathBuf, bool)>>>>;
pub(super) type RemoteCallbackCell =
    Rc<RefCell<Option<Box<dyn FnOnce(PostgresDialogResult, bool)>>>>;
type BusyFn = Rc<dyn Fn(bool, &str, &str)>;

pub(super) struct ConnectActionCtx {
    pub dialog: Window,
    pub sqlite_tab: ToggleButton,
    pub pg_tab: ToggleButton,
    pub mysql_tab: ToggleButton,
    pub mongo_tab: ToggleButton,
    pub browse_btn: Button,
    pub create_btn: Button,
    pub sqlite_name_entry: Entry,
    pub pg_form: PostgresForm,
    pub mysql_form: MysqlForm,
    pub mongo_form: MongoForm,
    pub selected_sqlite: Rc<RefCell<Option<(PathBuf, bool)>>>,
    pub show_feedback: FeedbackFn,
    pub feedback_label: Label,
    pub test_btn: Button,
    pub cancel_btn: Button,
    pub connect_btn: Button,
    pub registry: Arc<DriverRegistry>,
    pub on_sqlite: SqliteCallbackCell,
    pub on_postgres: RemoteCallbackCell,
    pub on_mysql: RemoteCallbackCell,
    pub on_mongo: RemoteCallbackCell,
}

pub(super) fn attach_connect_actions(ctx: ConnectActionCtx) {
    let dialog = ctx.dialog;
    let sqlite_tab = ctx.sqlite_tab;
    let pg_tab = ctx.pg_tab;
    let mysql_tab = ctx.mysql_tab;
    let mongo_tab = ctx.mongo_tab;
    let browse_btn = ctx.browse_btn;
    let create_btn = ctx.create_btn;
    let sqlite_name_entry = ctx.sqlite_name_entry;
    let pg_form = ctx.pg_form;
    let mysql_form = ctx.mysql_form;
    let mongo_form = ctx.mongo_form;
    let selected_sqlite = ctx.selected_sqlite;
    let show_feedback = ctx.show_feedback;
    let feedback_label = ctx.feedback_label;
    let test_btn = ctx.test_btn;
    let cancel_btn = ctx.cancel_btn;
    let connect_btn = ctx.connect_btn;
    let registry = ctx.registry;
    let on_sqlite_cb = ctx.on_sqlite;
    let on_pg_cb = ctx.on_postgres;
    let on_mysql_cb = ctx.on_mysql;
    let on_mongo_cb = ctx.on_mongo;

    let set_busy: BusyFn = {
        let sqlite_tab = sqlite_tab.clone();
        let pg_tab = pg_tab.clone();
        let mysql_tab = mysql_tab.clone();
        let mongo_tab = mongo_tab.clone();
        let browse_btn = browse_btn.clone();
        let create_btn = create_btn.clone();
        let sqlite_name_entry = sqlite_name_entry.clone();
        let pg_form = pg_form.clone();
        let mysql_form = mysql_form.clone();
        let mongo_form = mongo_form.clone();
        let test_btn = test_btn.clone();
        let cancel_btn = cancel_btn.clone();
        let connect_btn = connect_btn.clone();

        Rc::new(move |busy: bool, connect_label: &str, test_label: &str| {
            let sensitive = !busy;
            sqlite_tab.set_sensitive(sensitive);
            pg_tab.set_sensitive(sensitive);
            mysql_tab.set_sensitive(sensitive);
            mongo_tab.set_sensitive(sensitive);
            browse_btn.set_sensitive(sensitive);
            create_btn.set_sensitive(sensitive);
            sqlite_name_entry.set_sensitive(sensitive);
            pg_form.set_sensitive(sensitive);
            mysql_form.set_sensitive(sensitive);
            mongo_form.set_sensitive(sensitive);
            test_btn.set_sensitive(sensitive);
            cancel_btn.set_sensitive(sensitive);
            connect_btn.set_sensitive(sensitive);
            connect_btn.set_label(connect_label);
            test_btn.set_label(test_label);
        })
    };

    // PostgreSQL Test Connection.
    {
        let dialog_test = dialog.clone();
        let pg_form = pg_form.clone();
        let mysql_form = mysql_form.clone();
        let mysql_tab = mysql_tab.clone();
        let mongo_form = mongo_form.clone();
        let mongo_tab = mongo_tab.clone();
        let set_busy = set_busy.clone();
        let show_feedback = show_feedback.clone();
        let feedback_label = feedback_label.clone();
        let registry = registry.clone();

        test_btn.connect_clicked(move |_| {
            let inputs = if mysql_tab.is_active() {
                mysql_form.read_inputs()
            } else if mongo_tab.is_active() {
                mongo_form.read_inputs()
            } else {
                pg_form.read_inputs()
            };
            let (_, config) = match inputs {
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

    let attempt_connect = {
        let dialog = dialog.clone();
        let sqlite_tab = sqlite_tab.clone();
        let mysql_tab = mysql_tab.clone();
        let mongo_tab = mongo_tab.clone();
        let selected_sqlite = selected_sqlite.clone();
        let pg_form = pg_form.clone();
        let mysql_form = mysql_form.clone();
        let mongo_form = mongo_form.clone();
        let set_busy = set_busy.clone();
        let show_feedback = show_feedback.clone();
        let feedback_label = feedback_label.clone();
        let registry = registry.clone();
        let on_sqlite_cb = on_sqlite_cb.clone();
        let on_pg_cb = on_pg_cb.clone();
        let on_mysql_cb = on_mysql_cb.clone();
        let on_mongo_cb = on_mongo_cb.clone();

        Rc::new(move || {
            if sqlite_tab.is_active() {
                let Some((path, create_new)) = selected_sqlite.borrow().clone() else {
                    show_feedback("Select a SQLite file or click Create new… first.", true);
                    return;
                };
                if create_new && path.exists() {
                    show_feedback("That file already exists. Choose another filename.", true);
                    return;
                }
                if !create_new && !path.is_file() {
                    show_feedback("Database file does not exist on disk.", true);
                    return;
                }
                let alias = sqlite_name_entry.text().trim().to_string();
                let custom_name = (!alias.is_empty()).then_some(alias);
                dialog.close();
                if let Some(cb) = on_sqlite_cb.borrow_mut().take() {
                    cb(custom_name, path, create_new);
                }
                return;
            }

            let is_mysql = mysql_tab.is_active();
            let is_mongo = mongo_tab.is_active();
            let form_inputs = if is_mysql {
                mysql_form.read_inputs()
            } else if is_mongo {
                mongo_form.read_inputs()
            } else {
                pg_form.read_inputs()
            };
            let (custom_name, config) = match form_inputs {
                Ok(parsed) => parsed,
                Err(err) => {
                    show_feedback(&err, true);
                    return;
                }
            };

            feedback_label.set_visible(false);
            set_busy(true, "Connecting…", "Test Connection");

            let dialog_done = dialog.clone();
            let pg_form_done = pg_form.clone();
            let mysql_form_done = mysql_form.clone();
            let mongo_form_done = mongo_form.clone();
            let set_busy_done = set_busy.clone();
            let show_feedback_done = show_feedback.clone();
            let on_pg_done = on_pg_cb.clone();
            let on_mysql_done = on_mysql_cb.clone();
            let on_mongo_done = on_mongo_cb.clone();
            let cfg_done = config.clone();
            let save_conn = if is_mysql {
                mysql_form.save_connection_checked()
            } else if is_mongo {
                mongo_form.save_connection_checked()
            } else {
                pg_form.save_connection_checked()
            };

            spawn_connect_task(&dialog, registry.clone(), config, move |res| match res {
                Ok(backend) => {
                    if save_conn {
                        if cfg_done.driver == "mysql" {
                            let _ = mysql_form_done.sync_keyring(
                                custom_name.as_deref(),
                                &cfg_done,
                                true,
                            );
                        } else if cfg_done.driver == "mongodb" {
                            if let Err(err) = mongo_form_done.sync_keyring(
                                custom_name.as_deref(),
                                &cfg_done,
                                true,
                            ) {
                                set_busy_done(false, "Connect", "Test Connection");
                                show_feedback_done(
                                    &format!("Connected, but failed to update OS keyring: {err}"),
                                    true,
                                );
                                return;
                            }
                        } else {
                            let _ =
                                pg_form_done.sync_keyring(custom_name.as_deref(), &cfg_done, true);
                        }
                    }
                    dialog_done.close();
                    let result = PostgresDialogResult {
                        custom_name,
                        config: cfg_done.clone(),
                        backend,
                    };
                    if cfg_done.driver == "mysql" {
                        if let Some(cb) = on_mysql_done.borrow_mut().take() {
                            cb(result, save_conn)
                        }
                    } else if cfg_done.driver == "mongodb" {
                        if let Some(cb) = on_mongo_done.borrow_mut().take() {
                            cb(result, save_conn)
                        }
                    } else if let Some(cb) = on_pg_done.borrow_mut().take() {
                        cb(result, save_conn)
                    }
                }
                Err(error) => {
                    set_busy_done(false, "Connect", "Test Connection");
                    show_feedback_done(&error.to_string(), true);
                }
            });
        })
    };

    pg_form.connect_activate({
        let submit = attempt_connect.clone();
        move || submit()
    });
    mysql_form.connect_activate({
        let submit = attempt_connect.clone();
        move || submit()
    });
    mongo_form.connect_activate({
        let submit = attempt_connect.clone();
        move || submit()
    });
    {
        let submit = attempt_connect.clone();
        connect_btn.connect_clicked(move |_| submit());
    }
}
