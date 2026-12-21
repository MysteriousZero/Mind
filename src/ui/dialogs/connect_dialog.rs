use crate::db::registry::DriverRegistry;
use crate::ui::components::icon;
use crate::ui::dialogs::database_dialog::pick_sqlite_file;
use crate::ui::dialogs::mongo_dialog::MongoForm;
use crate::ui::dialogs::mysql_dialog::MysqlForm;
use crate::ui::dialogs::postgres_dialog::{PostgresDialogResult, PostgresForm, spawn_connect_task};
use gtk::prelude::*;
use gtk::{
    Align, ApplicationWindow, Box as GtkBox, Button, Label, Orientation, ToggleButton, Window,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

struct ComingSoonDbms {
    icon_name: &'static str,
    label: &'static str,
    tooltip_name: &'static str,
}

const COMING_SOON_DBMS: &[ComingSoonDbms] = &[
    ComingSoonDbms {
        icon_name: "redis",
        label: "Redis",
        tooltip_name: "Redis",
    },
    ComingSoonDbms {
        icon_name: "mariadb",
        label: "MariaDB",
        tooltip_name: "MariaDB",
    },
    ComingSoonDbms {
        icon_name: "sqlserver",
        label: "SQL Server",
        tooltip_name: "SQL Server",
    },
];

fn build_tab_content(icon_name: &str, label_text: &str) -> GtkBox {
    let content = GtkBox::new(Orientation::Vertical, 5);
    content.set_halign(Align::Center);
    content.set_valign(Align::Center);

    let img = icon::dbms_image(icon_name, 26);
    img.set_halign(Align::Center);

    let label = Label::new(Some(label_text));
    label.add_css_class("caption");
    label.set_halign(Align::Center);

    content.append(&img);
    content.append(&label);
    content
}

fn build_active_tab(icon_name: &str, label_text: &str) -> ToggleButton {
    let tab = ToggleButton::new();
    tab.add_css_class("dbms-tab");
    tab.set_hexpand(true);
    tab.set_child(Some(&build_tab_content(icon_name, label_text)));
    tab
}

fn coming_soon_tooltip(name: &str) -> String {
    format!("{name} coming soon")
}

fn build_muted_tab(spec: &ComingSoonDbms) -> Button {
    let tab = Button::new();
    tab.add_css_class("dbms-tab-muted");
    tab.set_hexpand(true);
    tab.set_focusable(false);
    tab.set_tooltip_text(Some(&coming_soon_tooltip(spec.tooltip_name)));
    tab.set_child(Some(&build_tab_content(spec.icon_name, spec.label)));
    tab
}

pub fn show_connect_dialog(
    parent: &ApplicationWindow,
    registry: Arc<DriverRegistry>,
    on_sqlite: impl FnOnce(PathBuf, bool) + 'static,
    on_postgres: impl FnOnce(PostgresDialogResult, bool) + 'static,
    on_mysql: impl FnOnce(PostgresDialogResult, bool) + 'static,
    on_mongo: impl FnOnce(PostgresDialogResult, bool) + 'static,
) {
    const DIALOG_WIDTH: i32 = 590;

    let dialog = Window::builder()
        .title("Connect")
        .transient_for(parent)
        .modal(true)
        .default_width(DIALOG_WIDTH)
        .resizable(false)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 14);
    outer.set_margin_start(18);
    outer.set_margin_end(18);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);

    // DBMS tabs bar with Devicon SVG icons.
    let tab_bar = GtkBox::new(Orientation::Horizontal, 4);
    tab_bar.set_homogeneous(true);
    tab_bar.add_css_class("dbms-tab-bar");

    let sqlite_tab = build_active_tab("sqlite", "SQLite");
    let pg_tab = build_active_tab("postgresql", "PostgreSQL");
    let mysql_tab = build_active_tab("mysql", "MySQL");
    let mongo_tab = build_active_tab("mongodb", "MongoDB");
    pg_tab.set_group(Some(&sqlite_tab));
    mysql_tab.set_group(Some(&sqlite_tab));
    mongo_tab.set_group(Some(&sqlite_tab));
    sqlite_tab.set_active(true);

    tab_bar.append(&sqlite_tab);
    tab_bar.append(&pg_tab);
    tab_bar.append(&mysql_tab);
    tab_bar.append(&mongo_tab);
    for spec in COMING_SOON_DBMS {
        tab_bar.append(&build_muted_tab(spec));
    }
    outer.append(&tab_bar);

    // Feedback label shared across modes.
    let feedback_label = Label::new(None);
    feedback_label.set_xalign(0.0);
    feedback_label.set_wrap(true);
    feedback_label.set_visible(false);

    let show_feedback = {
        let feedback_label = feedback_label.clone();
        Rc::new(move |text: &str, is_error: bool| {
            if is_error {
                feedback_label.remove_css_class("plan-badge-ok");
                feedback_label.add_css_class("error-label");
            } else {
                feedback_label.remove_css_class("error-label");
                feedback_label.add_css_class("plan-badge-ok");
            }
            feedback_label.set_text(text);
            feedback_label.set_visible(true);
        })
    };

    // SQLite field set.
    let sqlite_panel = GtkBox::new(Orientation::Vertical, 8);
    let sqlite_file_row = GtkBox::new(Orientation::Horizontal, 8);
    let file_label = Label::new(Some("File"));
    file_label.add_css_class("dim-label");
    file_label.set_width_chars(9);
    file_label.set_xalign(0.0);

    let browse_btn = Button::with_label("Browse…");
    let create_btn = Button::with_label("Create new…");
    sqlite_file_row.append(&file_label);
    sqlite_file_row.append(&browse_btn);
    sqlite_file_row.append(&create_btn);

    let sqlite_selection_label = Label::new(Some(
        "Choose an existing database file or create a new one.",
    ));
    sqlite_selection_label.add_css_class("dim-label");
    sqlite_selection_label.add_css_class("caption");
    sqlite_selection_label.set_xalign(0.0);
    sqlite_selection_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);

    sqlite_panel.append(&sqlite_file_row);
    sqlite_panel.append(&sqlite_selection_label);
    outer.append(&sqlite_panel);

    // PostgreSQL field set (compact form).
    let pg_form = PostgresForm::build(&dialog, None, None, true, {
        let show = show_feedback.clone();
        move |msg, err| show(msg, err)
    });
    pg_form.widget.set_visible(false);
    outer.append(&pg_form.widget);
    let mysql_form = MysqlForm::build(&dialog, None, None, true, {
        let show = show_feedback.clone();
        move |msg, err| show(msg, err)
    });
    mysql_form.widget.set_visible(false);
    outer.append(&mysql_form.widget);
    let mongo_form = MongoForm::build(&dialog, None, None, true, {
        let show = show_feedback.clone();
        move |msg, err| show(msg, err)
    });
    mongo_form.widget.set_visible(false);
    outer.append(&mongo_form.widget);

    outer.append(&feedback_label);

    // Footer buttons.
    let footer = GtkBox::new(Orientation::Horizontal, 8);
    let test_btn = Button::with_label("Test Connection");
    test_btn.set_visible(false);
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let cancel_btn = Button::with_label("Cancel");
    let connect_btn = Button::with_label("Connect");
    connect_btn.add_css_class("suggested-action");

    footer.append(&test_btn);
    footer.append(&spacer);
    footer.append(&cancel_btn);
    footer.append(&connect_btn);
    outer.append(&footer);

    dialog.set_child(Some(&outer));

    let selected_sqlite: Rc<RefCell<Option<(PathBuf, bool)>>> = Rc::new(RefCell::new(None));

    // Toggle visible field set based on active DBMS tab.
    {
        let sync_tabs = Rc::new({
            let sqlite_tab = sqlite_tab.clone();
            let pg_tab = pg_tab.clone();
            let mysql_tab = mysql_tab.clone();
            let mongo_tab = mongo_tab.clone();
            let sqlite_panel = sqlite_panel.clone();
            let pg_widget = pg_form.widget.clone();
            let pg_form = pg_form.clone();
            let mysql_widget = mysql_form.widget.clone();
            let mysql_form = mysql_form.clone();
            let mongo_widget = mongo_form.widget.clone();
            let mongo_form = mongo_form.clone();
            let test_btn = test_btn.clone();
            let feedback_label = feedback_label.clone();
            let dialog_resize = dialog.clone();

            move || {
                let is_sqlite = sqlite_tab.is_active();
                let is_postgres = pg_tab.is_active();
                let is_mysql = mysql_tab.is_active();
                let is_mongo = mongo_tab.is_active();
                sqlite_panel.set_visible(is_sqlite);
                pg_widget.set_visible(is_postgres);
                mysql_widget.set_visible(is_mysql);
                mongo_widget.set_visible(is_mongo);
                test_btn.set_visible(!is_sqlite);
                feedback_label.set_visible(false);
                dialog_resize.set_default_size(DIALOG_WIDTH, -1);
                if is_postgres {
                    pg_form.grab_default_focus(false);
                } else if is_mysql {
                    mysql_form.grab_default_focus(false);
                } else if is_mongo {
                    mongo_form.grab_default_focus(false);
                }
            }
        });

        for tab in [&sqlite_tab, &pg_tab, &mysql_tab, &mongo_tab] {
            let sync = sync_tabs.clone();
            tab.connect_toggled(move |btn| {
                if btn.is_active() {
                    sync();
                }
            });
        }
    }

    // SQLite Browse… / Create new… pickers.
    let attach_picker = |button: &Button, create_new: bool| {
        let dialog_pick = dialog.clone();
        let selected_sqlite = selected_sqlite.clone();
        let sqlite_selection_label = sqlite_selection_label.clone();
        let feedback_label = feedback_label.clone();
        let show_feedback = show_feedback.clone();
        let connect_btn = connect_btn.clone();

        button.connect_clicked(move |_| {
            let dialog_cb = dialog_pick.clone();
            let selected_cb = selected_sqlite.clone();
            let label_cb = sqlite_selection_label.clone();
            let feedback_cb = feedback_label.clone();
            let show_err = show_feedback.clone();
            let connect_cb = connect_btn.clone();

            pick_sqlite_file(
                &dialog_cb,
                create_new,
                move |err| show_err(&err, true),
                move |path| {
                    let prefix = if create_new { "Create" } else { "Open" };
                    label_cb.set_text(&format!("{prefix}: {}", path.display()));
                    *selected_cb.borrow_mut() = Some((path, create_new));
                    feedback_cb.set_visible(false);
                    connect_cb.grab_focus();
                },
            );
        });
    };
    attach_picker(&browse_btn, false);
    attach_picker(&create_btn, true);

    let set_busy = {
        let sqlite_tab = sqlite_tab.clone();
        let pg_tab = pg_tab.clone();
        let mysql_tab = mysql_tab.clone();
        let mongo_tab = mongo_tab.clone();
        let browse_btn = browse_btn.clone();
        let create_btn = create_btn.clone();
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

    let on_sqlite_cb = Rc::new(RefCell::new(Some(on_sqlite)));
    let on_pg_cb = Rc::new(RefCell::new(Some(on_postgres)));
    let on_mysql_cb = Rc::new(RefCell::new(Some(on_mysql)));
    let on_mongo_cb = Rc::new(RefCell::new(Some(on_mongo)));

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
                dialog.close();
                if let Some(cb) = on_sqlite_cb.borrow_mut().take() {
                    cb(path, create_new);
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
    {
        let dialog_cancel = dialog.clone();
        cancel_btn.connect_clicked(move |_| dialog_cancel.close());
    }

    let key_ctrl = gtk::EventControllerKey::new();
    {
        let dialog_esc = dialog.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                dialog_esc.close();
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
    }
    dialog.add_controller(key_ctrl);

    dialog.present();
    browse_btn.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::{COMING_SOON_DBMS, coming_soon_tooltip};

    #[test]
    fn formats_coming_soon_tooltips_for_muted_dbms_tabs() {
        let tooltips: Vec<String> = COMING_SOON_DBMS
            .iter()
            .map(|spec| coming_soon_tooltip(spec.tooltip_name))
            .collect();
        assert_eq!(
            tooltips,
            vec![
                "Redis coming soon",
                "MariaDB coming soon",
                "SQL Server coming soon",
            ]
        );
    }
}
