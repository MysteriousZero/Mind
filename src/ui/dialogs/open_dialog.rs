use crate::db::connections::ConnectionProfile;
use crate::ui::components::connection_switcher::profile_matches_query;
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{
    Align, ApplicationWindow, Box as GtkBox, Button, Label, ListBox, ListBoxRow, Orientation,
    PolicyType, ScrolledWindow, SearchEntry, SelectionMode, Window,
};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

pub fn format_profile_subtitle(profile: &ConnectionProfile) -> String {
    if profile.driver == "mongodb" {
        let cfg = profile.to_connection_config();
        if let Some(uri) = cfg.param("uri").map(str::trim).filter(|u| !u.is_empty()) {
            return crate::db::backend::sanitize_uri_credentials(uri);
        }
        return cfg
            .param("host")
            .filter(|h| !h.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| profile.path.clone());
    }
    if matches!(profile.driver.as_str(), "postgres" | "mysql") {
        let cfg = profile.to_connection_config();
        return cfg
            .param("host")
            .filter(|h| !h.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| profile.path.clone());
    }

    let parent = Path::new(&profile.path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| profile.path.clone());

    shorten_home_dir(&parent)
}

fn shorten_home_dir(path: &str) -> String {
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        if path == home {
            return "~".to_string();
        }
        if let Some(rest) = path.strip_prefix(&format!("{home}/")) {
            return format!("~/{rest}");
        }
    }
    path.to_string()
}

pub fn show_open_connection_dialog(
    parent: &ApplicationWindow,
    profiles: Vec<ConnectionProfile>,
    active_key: Option<String>,
    on_open: impl FnOnce(ConnectionProfile) + 'static,
) {
    let dialog = Window::builder()
        .title("Open")
        .transient_for(parent)
        .modal(true)
        .default_width(480)
        .default_height(380)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 10);
    outer.set_margin_start(16);
    outer.set_margin_end(16);
    outer.set_margin_top(14);
    outer.set_margin_bottom(14);

    let search_entry = SearchEntry::new();
    search_entry.set_placeholder_text(Some("Search…"));
    search_entry.set_hexpand(true);
    outer.append(&search_entry);

    let list_box = ListBox::new();
    list_box.set_selection_mode(SelectionMode::Single);
    list_box.set_activate_on_single_click(false);
    list_box.add_css_class("boxed-list");

    let empty_label = Label::new(Some("No saved connections yet. Use Connect… to add one."));
    empty_label.add_css_class("dim-label");
    empty_label.set_margin_top(24);
    empty_label.set_margin_bottom(24);
    empty_label.set_wrap(true);
    list_box.set_placeholder(Some(&empty_label));

    let scroller = ScrolledWindow::new();
    scroller.set_policy(PolicyType::Never, PolicyType::Automatic);
    scroller.set_vexpand(true);
    scroller.set_child(Some(&list_box));
    outer.append(&scroller);

    let footer = GtkBox::new(Orientation::Horizontal, 8);
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let cancel_btn = Button::with_label("Cancel");
    let open_btn = Button::with_label("Open");
    open_btn.add_css_class("suggested-action");
    footer.append(&spacer);
    footer.append(&cancel_btn);
    footer.append(&open_btn);
    outer.append(&footer);

    dialog.set_child(Some(&outer));

    let visible_profiles: Rc<RefCell<Vec<ConnectionProfile>>> = Rc::new(RefCell::new(Vec::new()));
    let all_profiles = Rc::new(profiles);
    let on_open_cb = Rc::new(RefCell::new(Some(on_open)));

    let populate = {
        let list_box = list_box.clone();
        let open_btn = open_btn.clone();
        let empty_label = empty_label.clone();
        let all_profiles = all_profiles.clone();
        let visible_profiles = visible_profiles.clone();
        let active_key = active_key.clone();

        Rc::new(move |query: &str| {
            while let Some(child) = list_box.first_child() {
                list_box.remove(&child);
            }

            let mut filtered = visible_profiles.borrow_mut();
            filtered.clear();
            for profile in all_profiles.iter() {
                if profile_matches_query(profile, query) {
                    filtered.push(profile.clone());
                }
            }

            if filtered.is_empty() {
                if query.trim().is_empty() {
                    empty_label.set_text("No saved connections yet. Use Connect… to add one.");
                } else {
                    empty_label.set_text("No matching connections.");
                }
                open_btn.set_sensitive(false);
                return;
            }

            for profile in filtered.iter() {
                let row_box = GtkBox::new(Orientation::Horizontal, 10);
                row_box.set_margin_start(10);
                row_box.set_margin_end(10);
                row_box.set_margin_top(8);
                row_box.set_margin_bottom(8);

                let icon_name =
                    if matches!(profile.driver.as_str(), "postgres" | "mysql" | "mongodb") {
                        "database"
                    } else {
                        "file-text"
                    };
                let item_icon = icon::sized_image(icon_name, 15);
                let is_active = active_key.as_deref() == Some(profile.key.as_str());
                if is_active {
                    item_icon.add_css_class("panel-toggle-active");
                } else {
                    item_icon.add_css_class("dim-label");
                }
                item_icon.set_valign(Align::Center);

                let exists = profile.driver != "sqlite" || Path::new(&profile.path).is_file();
                let name_text = if is_active {
                    format!("{} (active)", profile.name)
                } else if !exists {
                    format!("{} (missing)", profile.name)
                } else {
                    profile.name.clone()
                };
                let name_label = Label::new(Some(&name_text));
                name_label.set_xalign(0.0);
                name_label.set_hexpand(true);
                name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                if is_active {
                    name_label.add_css_class("heading");
                } else if !exists {
                    name_label.add_css_class("dim-label");
                }

                let subtitle = format_profile_subtitle(profile);
                let subtitle_label = Label::new(Some(&subtitle));
                subtitle_label.set_xalign(1.0);
                subtitle_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                subtitle_label.add_css_class("dim-label");
                subtitle_label.add_css_class("caption");

                row_box.append(&item_icon);
                row_box.append(&name_label);
                row_box.append(&subtitle_label);

                let row = ListBoxRow::new();
                row.set_tooltip_text(Some(&profile.path));
                row.set_child(Some(&row_box));
                list_box.append(&row);
            }

            if let Some(first) = list_box.row_at_index(0) {
                list_box.select_row(Some(&first));
                open_btn.set_sensitive(true);
            }
        })
    };

    populate("");

    {
        let populate = populate.clone();
        search_entry.connect_search_changed(move |entry| {
            populate(&entry.text());
        });
    }

    {
        let open_btn = open_btn.clone();
        list_box.connect_selected_rows_changed(move |lb| {
            open_btn.set_sensitive(lb.selected_row().is_some());
        });
    }

    let open_selected = {
        let dialog = dialog.clone();
        let list_box = list_box.clone();
        let visible_profiles = visible_profiles.clone();
        let on_open_cb = on_open_cb.clone();

        Rc::new(move || {
            let Some(row) = list_box.selected_row() else {
                return;
            };
            let idx = row.index();
            if idx < 0 {
                return;
            }
            let selected = visible_profiles.borrow().get(idx as usize).cloned();
            if let Some(profile) = selected {
                dialog.close();
                if let Some(cb) = on_open_cb.borrow_mut().take() {
                    cb(profile);
                }
            }
        })
    };

    {
        let open_selected = open_selected.clone();
        open_btn.connect_clicked(move |_| open_selected());
    }
    {
        let open_selected = open_selected.clone();
        list_box.connect_row_activated(move |_, row| {
            row.activate();
            open_selected();
        });
    }
    {
        let open_selected = open_selected.clone();
        search_entry.connect_activate(move |_| open_selected());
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
    search_entry.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::format_profile_subtitle;
    use crate::db::connections::ConnectionProfile;

    #[test]
    fn formats_postgres_and_sqlite_subtitles() {
        let pg = ConnectionProfile {
            id: 1,
            key: "postgres://db.acme.com:5432/analytics".into(),
            name: "prod-analytics".into(),
            path: "postgres://db.acme.com:5432/analytics".into(),
            driver: "postgres".into(),
            config_text: "host=db.acme.com\nport=5432\ndatabase=analytics\nuser=app".into(),
            pinned: false,
            last_opened_at: String::new(),
        };
        assert_eq!(format_profile_subtitle(&pg), "db.acme.com");

        let sqlite = ConnectionProfile {
            id: 2,
            key: "/tmp/work/shop/inventory.db".into(),
            name: "inventory.db".into(),
            path: "/tmp/work/shop/inventory.db".into(),
            driver: "sqlite".into(),
            config_text: String::new(),
            pinned: false,
            last_opened_at: String::new(),
        };
        assert_eq!(format_profile_subtitle(&sqlite), "/tmp/work/shop");

        let mysql = ConnectionProfile {
            id: 3,
            key: "mysql://mysql.acme.com:3306/shop".into(),
            name: "prod-mysql".into(),
            path: "mysql://mysql.acme.com:3306/shop".into(),
            driver: "mysql".into(),
            config_text: "host=mysql.acme.com\nport=3306\ndatabase=shop\nuser=app".into(),
            pinned: false,
            last_opened_at: String::new(),
        };
        assert_eq!(format_profile_subtitle(&mysql), "mysql.acme.com");
    }
}
