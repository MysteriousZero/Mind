use crate::db::backend::ConnectionConfig;
use crate::db::connections::ConnectionProfile;
use gtk::prelude::*;
use gtk::{
    Align, ApplicationWindow, Box as GtkBox, Button, Entry, Grid, Label, Orientation, Window,
};
use std::cell::RefCell;
use std::rc::Rc;

fn field_label(text: &str) -> Label {
    let label = Label::new(Some(text));
    label.set_xalign(0.0);
    label.add_css_class("dim-label");
    label
}

pub fn show_sqlite_profile_dialog(
    parent: &ApplicationWindow,
    profile: ConnectionProfile,
    on_save: impl FnOnce(Option<&str>, ConnectionConfig) + 'static,
) {
    let dialog = Window::builder()
        .title("Edit Connection Profile")
        .transient_for(parent)
        .modal(true)
        .default_width(440)
        .resizable(false)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 12);
    outer.set_margin_start(18);
    outer.set_margin_end(18);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);

    let grid = Grid::new();
    grid.set_row_spacing(8);
    grid.set_column_spacing(12);

    let name_entry = Entry::new();
    name_entry.set_hexpand(true);
    name_entry.set_text(&profile.name);
    name_entry.set_placeholder_text(Some("Display name"));

    let path_entry = Entry::new();
    path_entry.set_hexpand(true);
    path_entry.set_text(&profile.path);

    grid.attach(&field_label("Profile name"), 0, 0, 1, 1);
    grid.attach(&name_entry, 1, 0, 1, 1);
    grid.attach(&field_label("Database path"), 0, 1, 1, 1);
    grid.attach(&path_entry, 1, 1, 1, 1);
    outer.append(&grid);

    let error_label = Label::new(None);
    error_label.add_css_class("error-label");
    error_label.set_xalign(0.0);
    error_label.set_wrap(true);
    error_label.set_visible(false);
    outer.append(&error_label);

    let footer = GtkBox::new(Orientation::Horizontal, 8);
    footer.set_halign(Align::End);
    let cancel_btn = Button::with_label("Cancel");
    let save_btn = Button::with_label("Save");
    save_btn.add_css_class("suggested-action");
    footer.append(&cancel_btn);
    footer.append(&save_btn);
    outer.append(&footer);

    dialog.set_child(Some(&outer));

    let on_save_cb = Rc::new(RefCell::new(Some(on_save)));
    let submit = {
        let dialog = dialog.clone();
        let name_entry = name_entry.clone();
        let path_entry = path_entry.clone();
        let error_label = error_label.clone();
        let on_save_cb = on_save_cb.clone();

        Rc::new(move || {
            let trimmed_path = path_entry.text().trim().to_string();
            if trimmed_path.is_empty() {
                error_label.set_text("Database path cannot be empty.");
                error_label.set_visible(true);
                return;
            }
            let alias = name_entry.text().trim().to_string();
            let custom_name = (!alias.is_empty()).then_some(alias);
            let cfg = ConnectionConfig::sqlite(&trimmed_path);

            dialog.close();
            if let Some(cb) = on_save_cb.borrow_mut().take() {
                cb(custom_name.as_deref(), cfg);
            }
        })
    };

    for entry in [&name_entry, &path_entry] {
        let submit_act = submit.clone();
        entry.connect_activate(move |_| submit_act());
    }
    {
        let submit_click = submit.clone();
        save_btn.connect_clicked(move |_| submit_click());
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
    name_entry.grab_focus();
    name_entry.select_region(0, -1);
}
