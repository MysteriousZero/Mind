use super::connection_switcher::{ConnectionSwitcher, driver_display_label};
use crate::db::connections::ConnectionProfile;
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, Label, Orientation};
use std::path::Path;

impl ConnectionSwitcher {
    pub(super) fn build_row(&self, profile: &ConnectionProfile, is_active: bool) -> GtkBox {
        let row = GtkBox::new(Orientation::Horizontal, 4);
        row.add_css_class("connection-row");

        let exists = profile.driver != "sqlite" || Path::new(&profile.path).is_file();

        let select_button = Button::new();
        select_button.add_css_class("flat");
        select_button.set_hexpand(true);

        let content = GtkBox::new(Orientation::Horizontal, 8);
        let db_icon = icon::sized_image("database", 14);
        if is_active {
            db_icon.add_css_class("panel-toggle-active");
        } else {
            db_icon.add_css_class("dim-label");
        }
        db_icon.set_valign(Align::Center);

        let text_col = GtkBox::new(Orientation::Vertical, 1);
        text_col.set_hexpand(true);

        let title_text = if is_active {
            format!("{} (active)", profile.name)
        } else if !exists {
            format!("{} (missing)", profile.name)
        } else {
            profile.name.clone()
        };
        let name_label = Label::new(Some(&title_text));
        name_label.set_xalign(0.0);
        name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        if is_active {
            name_label.add_css_class("heading");
        } else if !exists {
            name_label.add_css_class("dim-label");
        }

        let path_text = format!(
            "{} · {}",
            driver_display_label(&profile.driver),
            profile.path
        );
        let path_label = Label::new(Some(&path_text));
        path_label.set_xalign(0.0);
        path_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        path_label.add_css_class("dim-label");
        path_label.add_css_class("caption");

        text_col.append(&name_label);
        text_col.append(&path_label);

        content.append(&db_icon);
        content.append(&text_col);
        select_button.set_child(Some(&content));

        {
            let popover = self.popover.clone();
            let on_select = self.on_select.clone();
            let profile_cloned = profile.clone();
            select_button.connect_clicked(move |_| {
                popover.popdown();
                if let Some(cb) = on_select.borrow().as_ref() {
                    cb(&profile_cloned);
                }
            });
        }

        let edit_button = Button::with_label("Edit");
        edit_button.add_css_class("flat");
        edit_button.add_css_class("find-option-btn");
        edit_button.set_valign(Align::Center);
        edit_button.set_tooltip_text(Some("Edit connection profile"));
        {
            let popover = self.popover.clone();
            let on_edit = self.on_edit.clone();
            let profile_cloned = profile.clone();
            edit_button.connect_clicked(move |_| {
                popover.popdown();
                if let Some(cb) = on_edit.borrow().as_ref() {
                    cb(&profile_cloned);
                }
            });
        }

        let pin_button = Button::new();
        pin_button.set_child(Some(&icon::sized_image("pin", 13)));
        pin_button.add_css_class("flat");
        pin_button.set_valign(Align::Center);
        if profile.pinned {
            pin_button.add_css_class("panel-toggle-active");
            pin_button.set_tooltip_text(Some("Unpin connection"));
        } else {
            pin_button.add_css_class("dim-label");
            pin_button.set_tooltip_text(Some("Pin connection"));
        }
        {
            let on_toggle_pin = self.on_toggle_pin.clone();
            let key = profile.key.clone();
            let next_pinned = !profile.pinned;
            pin_button.connect_clicked(move |_| {
                if let Some(cb) = on_toggle_pin.borrow().as_ref() {
                    cb(&key, next_pinned);
                }
            });
        }

        let remove_button = Button::new();
        remove_button.set_child(Some(&icon::sized_image("x", 12)));
        remove_button.add_css_class("flat");
        remove_button.add_css_class("dim-label");
        remove_button.set_valign(Align::Center);
        remove_button.set_tooltip_text(Some("Remove from recent connections"));
        {
            let on_remove = self.on_remove.clone();
            let key = profile.key.clone();
            remove_button.connect_clicked(move |_| {
                if let Some(cb) = on_remove.borrow().as_ref() {
                    cb(&key);
                }
            });
        }

        row.append(&select_button);
        row.append(&edit_button);
        row.append(&pin_button);
        row.append(&remove_button);
        row
    }
}
