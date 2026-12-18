use crate::db::registry::DriverRegistry;
use crate::ui::components::icon;
use crate::ui::dialogs::database_dialog::pick_sqlite_file;
use crate::ui::dialogs::postgres_dialog::{PostgresDialogResult, PostgresForm, spawn_connect_task};
use gtk::prelude::*;
use gtk::{
    Align, ApplicationWindow, Box as GtkBox, Button, Label, Orientation, ToggleButton, Window,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
struct MysqlForm {
    widget: GtkBox,
    host: gtk::Entry,
    port: gtk::Entry,
    database: gtk::Entry,
    user: gtk::Entry,
    password: gtk::PasswordEntry,
    name: gtk::Entry,
    remember: gtk::CheckButton,
}

impl MysqlForm {
    fn build(initial: Option<&crate::db::backend::ConnectionConfig>) -> Self {
        use gtk::{Entry, Grid, PasswordEntry};
        let widget = GtkBox::new(Orientation::Vertical, 8);
        let grid = Grid::new();
        grid.set_row_spacing(8);
        grid.set_column_spacing(12);
        let name = Entry::new();
        name.set_placeholder_text(Some("Optional profile name"));
        let host = Entry::new();
        host.set_text(initial.and_then(|c| c.param("host")).unwrap_or("localhost"));
        let port = Entry::new();
        port.set_text(initial.and_then(|c| c.param("port")).unwrap_or("3306"));
        let database = Entry::new();
        database.set_text(initial.and_then(|c| c.param("database")).unwrap_or(""));
        let user = Entry::new();
        user.set_text(initial.and_then(|c| c.param("user")).unwrap_or(""));
        let password = PasswordEntry::new();
        password.set_show_peek_icon(true);
        if let Some(pw) = initial.and_then(|c| c.param("password")) {
            password.set_text(pw)
        }
        for (i, (label, entry)) in [
            ("Profile name", &name),
            ("Host", &host),
            ("Port", &port),
            ("Database", &database),
            ("User", &user),
        ]
        .into_iter()
        .enumerate()
        {
            let l = Label::new(Some(label));
            l.set_xalign(0.0);
            l.add_css_class("dim-label");
            grid.attach(&l, 0, i as i32, 1, 1);
            grid.attach(entry, 1, i as i32, 1, 1);
            entry.set_hexpand(true);
        }
        let password_label = Label::new(Some("Password"));
        password_label.set_xalign(0.0);
        password_label.add_css_class("dim-label");
        grid.attach(&password_label, 0, 5, 1, 1);
        grid.attach(&password, 1, 5, 1, 1);
        password.set_hexpand(true);
        let remember = gtk::CheckButton::with_label("Save this connection");
        remember.set_active(true);
        grid.attach(&remember, 1, 6, 1, 1);
        let tls = Label::new(Some(
            "TLS is enabled when the server offers it; provide sslrootcert in an edited profile to verify a private CA.",
        ));
        tls.add_css_class("dim-label");
        tls.set_wrap(true);
        widget.append(&grid);
        widget.append(&tls);
        Self {
            widget,
            host,
            port,
            database,
            user,
            password,
            name,
            remember,
        }
    }
    fn read_inputs(
        &self,
    ) -> Result<(Option<String>, crate::db::backend::ConnectionConfig), String> {
        let host = self.host.text().trim().to_string();
        let port = self.port.text().trim().to_string();
        let db = self.database.text().trim().to_string();
        let user = self.user.text().trim().to_string();
        if host.is_empty() || user.is_empty() {
            return Err("Host and User are required.".into());
        }
        if port.parse::<u16>().is_err() {
            return Err("Port must be a number between 1 and 65535.".into());
        }
        let name = self.name.text().trim().to_string();
        let mut cfg = crate::db::backend::ConnectionConfig::new("mysql")
            .with_param("host", host)
            .with_param("port", port)
            .with_param("user", user)
            .with_param("password", self.password.text());
        if !db.is_empty() {
            cfg = cfg.with_param("database", db)
        }
        Ok(((!name.is_empty()).then_some(name), cfg))
    }
    fn save_connection_checked(&self) -> bool {
        self.remember.is_active()
    }
    fn set_sensitive(&self, sensitive: bool) {
        self.widget.set_sensitive(sensitive)
    }
    fn connect_activate(&self, submit: impl Fn() + Clone + 'static) {
        for entry in [&self.host, &self.port, &self.database, &self.user] {
            let submit = submit.clone();
            entry.connect_activate(move |_| submit());
        }
        let submit = submit.clone();
        self.password.connect_activate(move |_| submit());
    }
    fn sync_keyring(
        &self,
        name: Option<&str>,
        config: &crate::db::backend::ConnectionConfig,
        remember: bool,
    ) {
        let _ = crate::ui::dialogs::postgres_dialog::sync_keyring_secret(
            remember, false, None, None, name, config,
        );
    }
}

struct ComingSoonDbms {
    icon_name: &'static str,
    label: &'static str,
    tooltip_name: &'static str,
}

const COMING_SOON_DBMS: &[ComingSoonDbms] = &[
    ComingSoonDbms {
        icon_name: "mongodb",
        label: "MongoDB",
        tooltip_name: "MongoDB",
    },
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
    pg_tab.set_group(Some(&sqlite_tab));
    mysql_tab.set_group(Some(&sqlite_tab));
    sqlite_tab.set_active(true);

    tab_bar.append(&sqlite_tab);
    tab_bar.append(&pg_tab);
    tab_bar.append(&mysql_tab);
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
    let mysql_form = MysqlForm::build(None);
    mysql_form.widget.set_visible(false);
    outer.append(&mysql_form.widget);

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
        let sqlite_tab_ref = sqlite_tab.clone();
        let pg_tab = pg_tab.clone();
        let sqlite_panel = sqlite_panel.clone();
        let pg_widget = pg_form.widget.clone();
        let pg_form = pg_form.clone();
        let mysql_tab = mysql_tab.clone();
        let mysql_widget = mysql_form.widget.clone();
        let test_btn = test_btn.clone();
        let feedback_label = feedback_label.clone();
        let dialog_resize = dialog.clone();

        sqlite_tab.connect_toggled(move |_| {
            let is_sqlite = sqlite_tab_ref.is_active();
            let is_postgres = pg_tab.is_active();
            sqlite_panel.set_visible(is_sqlite);
            pg_widget.set_visible(is_postgres);
            mysql_widget.set_visible(!is_sqlite && !is_postgres);
            test_btn.set_visible(!is_sqlite);
            feedback_label.set_visible(false);
            dialog_resize.set_default_size(DIALOG_WIDTH, -1);
            if !is_sqlite && is_postgres {
                pg_form.grab_default_focus(false);
            }
        });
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
        let browse_btn = browse_btn.clone();
        let create_btn = create_btn.clone();
        let pg_form = pg_form.clone();
        let mysql_form = mysql_form.clone();
        let test_btn = test_btn.clone();
        let cancel_btn = cancel_btn.clone();
        let connect_btn = connect_btn.clone();

        Rc::new(move |busy: bool, connect_label: &str, test_label: &str| {
            let sensitive = !busy;
            sqlite_tab.set_sensitive(sensitive);
            pg_tab.set_sensitive(sensitive);
            mysql_tab.set_sensitive(sensitive);
            browse_btn.set_sensitive(sensitive);
            create_btn.set_sensitive(sensitive);
            pg_form.set_sensitive(sensitive);
            mysql_form.set_sensitive(sensitive);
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
        let set_busy = set_busy.clone();
        let show_feedback = show_feedback.clone();
        let feedback_label = feedback_label.clone();
        let registry = registry.clone();

        test_btn.connect_clicked(move |_| {
            let inputs = if mysql_tab.is_active() {
                mysql_form.read_inputs()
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

    let attempt_connect = {
        let dialog = dialog.clone();
        let sqlite_tab = sqlite_tab.clone();
        let mysql_tab = mysql_tab.clone();
        let selected_sqlite = selected_sqlite.clone();
        let pg_form = pg_form.clone();
        let mysql_form = mysql_form.clone();
        let set_busy = set_busy.clone();
        let show_feedback = show_feedback.clone();
        let feedback_label = feedback_label.clone();
        let registry = registry.clone();
        let on_sqlite_cb = on_sqlite_cb.clone();
        let on_pg_cb = on_pg_cb.clone();
        let on_mysql_cb = on_mysql_cb.clone();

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
            let form_inputs = if is_mysql {
                mysql_form.read_inputs()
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
            let set_busy_done = set_busy.clone();
            let show_feedback_done = show_feedback.clone();
            let on_pg_done = on_pg_cb.clone();
            let on_mysql_done = on_mysql_cb.clone();
            let cfg_done = config.clone();
            let save_conn = if is_mysql {
                mysql_form.save_connection_checked()
            } else {
                pg_form.save_connection_checked()
            };

            spawn_connect_task(&dialog, registry.clone(), config, move |res| match res {
                Ok(backend) => {
                    if save_conn {
                        if cfg_done.driver == "mysql" {
                            mysql_form_done.sync_keyring(custom_name.as_deref(), &cfg_done, true);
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
                "MongoDB coming soon",
                "Redis coming soon",
                "MariaDB coming soon",
                "SQL Server coming soon",
            ]
        );
    }
}
