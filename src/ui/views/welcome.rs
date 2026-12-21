use crate::db::connections::ConnectionProfile;
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, Image, Label, Orientation};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

type OpenRecentCallback = Rc<RefCell<Option<Rc<dyn Fn(&ConnectionProfile)>>>>;

#[derive(Clone)]
pub struct WelcomeView {
    pub root: GtkBox,
    logo: Image,
    title_label: Label,
    subtitle_label: Label,
    db_actions_box: GtkBox,
    new_query_button: Button,
    shortcuts_label: Label,
    recent_section: GtkBox,
    recent_list: GtkBox,
    has_recent: Rc<Cell<bool>>,
    on_open_recent: OpenRecentCallback,
}

impl WelcomeView {
    pub fn set_connected(&self, connected: bool) {
        if connected {
            self.logo.set_icon_name(Some("database-symbolic"));
            self.logo.set_pixel_size(40);
            self.logo.add_css_class("dim-label");
            self.title_label.set_text("No Query Tabs Open");
            self.subtitle_label.set_text(
                "Open a SQL query tab or double-click a table in the explorer to browse rows.",
            );
            self.db_actions_box.set_visible(false);
            self.new_query_button.set_visible(true);
            self.new_query_button.add_css_class("suggested-action");
            self.recent_section.set_visible(false);
            self.shortcuts_label
                .set_text("Ctrl+T  New Query   ·   Ctrl+O  Open");
        } else {
            self.logo.set_icon_name(Some(crate::app::APP_ID));
            self.logo.set_pixel_size(56);
            self.logo.remove_css_class("dim-label");
            self.title_label.set_text("Welcome to Mind");
            self.subtitle_label.set_text(
                "Open a recent connection or connect to SQLite, PostgreSQL, MySQL, or MongoDB.",
            );
            self.db_actions_box.set_visible(true);
            self.new_query_button.set_visible(false);
            self.new_query_button.remove_css_class("suggested-action");
            self.recent_section.set_visible(self.has_recent.get());
            self.shortcuts_label
                .set_text("Ctrl+K  Connect   ·   Ctrl+O  Open");
        }
    }

    pub fn set_on_open_recent(&self, handler: impl Fn(&ConnectionProfile) + 'static) {
        *self.on_open_recent.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_recent_connections(&self, profiles: &[ConnectionProfile]) {
        while let Some(child) = self.recent_list.first_child() {
            self.recent_list.remove(&child);
        }

        let visible_profiles: Vec<&ConnectionProfile> = profiles
            .iter()
            .filter(|p| p.driver != "sqlite" || Path::new(&p.path).is_file())
            .take(5)
            .collect();

        let has_any = !visible_profiles.is_empty();
        self.has_recent.set(has_any);
        self.recent_section
            .set_visible(has_any && self.db_actions_box.is_visible());

        for profile in visible_profiles {
            let button = Button::new();
            button.add_css_class("flat");
            button.add_css_class("welcome-recent-btn");

            let row = GtkBox::new(Orientation::Horizontal, 8);
            let icon_name = if profile.pinned { "pin" } else { "database" };
            let img = icon::sized_image(icon_name, 14);
            img.add_css_class("dim-label");
            img.set_valign(Align::Center);

            let name_label = Label::new(Some(&profile.name));
            name_label.set_xalign(0.0);

            let driver_tag = match profile.driver.as_str() {
                "postgres" => "PostgreSQL",
                "mysql" => "MySQL",
                "mongodb" => "MongoDB",
                "sqlite" => "SQLite",
                _ => &profile.driver,
            };
            let path_label = Label::new(Some(&format!("{driver_tag} · {}", profile.path)));
            path_label.set_xalign(1.0);
            path_label.set_hexpand(true);
            path_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            path_label.set_max_width_chars(36);
            path_label.add_css_class("dim-label");
            path_label.add_css_class("caption");

            row.append(&img);
            row.append(&name_label);
            row.append(&path_label);
            button.set_child(Some(&row));

            let on_open_recent = self.on_open_recent.clone();
            let profile_cloned = profile.clone();
            button.connect_clicked(move |_| {
                if let Some(cb) = on_open_recent.borrow().as_ref() {
                    cb(&profile_cloned);
                }
            });

            self.recent_list.append(&button);
        }
    }
}

fn action_button(icon_name: &str, label_text: &str, action_name: &str) -> Button {
    let content = GtkBox::new(Orientation::Horizontal, 6);
    content.set_halign(Align::Center);
    content.append(&icon::image(icon_name));
    content.append(&Label::new(Some(label_text)));

    let button = Button::new();
    button.set_child(Some(&content));
    button.set_action_name(Some(action_name));
    button
}

pub fn build() -> WelcomeView {
    let root = GtkBox::new(Orientation::Vertical, 12);
    root.set_halign(Align::Center);
    root.set_valign(Align::Center);
    root.set_hexpand(true);
    root.set_vexpand(true);
    root.set_margin_start(24);
    root.set_margin_end(24);
    root.set_margin_top(24);
    root.set_margin_bottom(24);

    let logo = Image::from_icon_name(crate::app::APP_ID);
    logo.set_pixel_size(56);

    let title_label = Label::new(None);
    title_label.add_css_class("title-2");
    title_label.set_justify(gtk::Justification::Center);

    let subtitle_label = Label::new(None);
    subtitle_label.add_css_class("dim-label");
    subtitle_label.set_wrap(true);
    subtitle_label.set_max_width_chars(46);
    subtitle_label.set_justify(gtk::Justification::Center);

    let db_actions_box = GtkBox::new(Orientation::Horizontal, 8);
    db_actions_box.set_halign(Align::Center);

    let connect_button = action_button("database", "Connect", "win.connect-database");
    connect_button.add_css_class("suggested-action");

    let open_button = action_button("folder", "Open", "win.open-connection");

    db_actions_box.append(&connect_button);
    db_actions_box.append(&open_button);

    let new_query_button = action_button("file-plus", "New Query Tab", "win.new-query");
    new_query_button.set_halign(Align::Center);

    let actions_row = GtkBox::new(Orientation::Horizontal, 8);
    actions_row.set_halign(Align::Center);
    actions_row.set_margin_top(6);
    actions_row.append(&db_actions_box);
    actions_row.append(&new_query_button);

    let shortcuts_label = Label::new(None);
    shortcuts_label.add_css_class("dim-label");
    shortcuts_label.add_css_class("caption");
    shortcuts_label.set_margin_top(6);

    let recent_section = GtkBox::new(Orientation::Vertical, 4);
    recent_section.set_halign(Align::Center);
    recent_section.set_width_request(420);
    recent_section.set_margin_top(8);
    recent_section.set_visible(false);

    let recent_title = Label::new(Some("Recent Connections"));
    recent_title.add_css_class("dim-label");
    recent_title.add_css_class("caption");
    recent_title.set_xalign(0.0);
    recent_title.set_margin_start(10);

    let recent_list = GtkBox::new(Orientation::Vertical, 2);
    recent_section.append(&recent_title);
    recent_section.append(&recent_list);

    root.append(&logo);
    root.append(&title_label);
    root.append(&subtitle_label);
    root.append(&actions_row);
    root.append(&shortcuts_label);
    root.append(&recent_section);

    let view = WelcomeView {
        root,
        logo,
        title_label,
        subtitle_label,
        db_actions_box,
        new_query_button,
        shortcuts_label,
        recent_section,
        recent_list,
        has_recent: Rc::new(Cell::new(false)),
        on_open_recent: Rc::new(RefCell::new(None)),
    };
    view.set_connected(false);
    view
}
