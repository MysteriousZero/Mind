use super::connect_dialog_actions::{ConnectActionCtx, attach_connect_actions};
use super::connect_dialog_tabs::{COMING_SOON_DBMS, build_active_tab, build_muted_tab};
use crate::db::registry::DriverRegistry;
use crate::ui::dialogs::database_dialog::pick_sqlite_file;
use crate::ui::dialogs::mongo_dialog::MongoForm;
use crate::ui::dialogs::mysql_dialog::MysqlForm;
use crate::ui::dialogs::postgres_dialog::{PostgresDialogResult, PostgresForm};
use gtk::prelude::*;
use gtk::{
    ApplicationWindow, Box as GtkBox, Button, Entry, FlowBox, Label, Orientation, SelectionMode,
    Window,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

pub fn show_connect_dialog(
    parent: &ApplicationWindow,
    registry: Arc<DriverRegistry>,
    on_sqlite: impl FnOnce(Option<String>, PathBuf, bool) + 'static,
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

    // DBMS tabs grid with Devicon/brand SVG icons.
    let tab_bar = FlowBox::builder()
        .homogeneous(true)
        .selection_mode(SelectionMode::None)
        .min_children_per_line(6)
        .max_children_per_line(6)
        .row_spacing(4)
        .column_spacing(4)
        .build();

    let sqlite_tab = build_active_tab("sqlite", "SQLite");
    let pg_tab = build_active_tab("postgresql", "PostgreSQL");
    let mysql_tab = build_active_tab("mysql", "MySQL");
    let mongo_tab = build_active_tab("mongodb", "MongoDB");
    pg_tab.set_group(Some(&sqlite_tab));
    mysql_tab.set_group(Some(&sqlite_tab));
    mongo_tab.set_group(Some(&sqlite_tab));
    sqlite_tab.set_active(true);

    tab_bar.insert(&sqlite_tab, -1);
    tab_bar.insert(&pg_tab, -1);
    tab_bar.insert(&mysql_tab, -1);
    tab_bar.insert(&mongo_tab, -1);
    for spec in COMING_SOON_DBMS {
        tab_bar.insert(&build_muted_tab(spec), -1);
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
    let sqlite_profile_row = GtkBox::new(Orientation::Horizontal, 8);
    let sqlite_profile_label = Label::new(Some("Profile"));
    sqlite_profile_label.add_css_class("dim-label");
    sqlite_profile_label.set_width_chars(9);
    sqlite_profile_label.set_xalign(0.0);

    let sqlite_name_entry = Entry::new();
    sqlite_name_entry.set_hexpand(true);
    sqlite_name_entry.set_placeholder_text(Some("Optional alias (e.g. Local SQLite)"));
    sqlite_profile_row.append(&sqlite_profile_label);
    sqlite_profile_row.append(&sqlite_name_entry);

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

    sqlite_panel.append(&sqlite_profile_row);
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

    attach_connect_actions(ConnectActionCtx {
        dialog: dialog.clone(),
        sqlite_tab,
        pg_tab,
        mysql_tab,
        mongo_tab,
        browse_btn: browse_btn.clone(),
        create_btn,
        sqlite_name_entry,
        pg_form,
        mysql_form,
        mongo_form,
        selected_sqlite,
        show_feedback,
        feedback_label,
        test_btn,
        cancel_btn: cancel_btn.clone(),
        connect_btn,
        registry,
        on_sqlite: Rc::new(RefCell::new(Some(Box::new(on_sqlite)))),
        on_postgres: Rc::new(RefCell::new(Some(Box::new(on_postgres)))),
        on_mysql: Rc::new(RefCell::new(Some(Box::new(on_mysql)))),
        on_mongo: Rc::new(RefCell::new(Some(Box::new(on_mongo)))),
    });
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
