use crate::db::connections::ConnectionProfile;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, Button, Label, MenuButton, Orientation, PolicyType, Popover, ScrolledWindow,
    SearchEntry, Separator,
};
use std::cell::RefCell;
use std::rc::Rc;

pub fn driver_display_label(driver: &str) -> &'static str {
    match driver {
        "postgres" => "PostgreSQL",
        "mysql" => "MySQL",
        "mongodb" => "MongoDB",
        "sqlite" => "SQLite",
        _ => "Database",
    }
}

pub fn profile_matches_query(profile: &ConnectionProfile, query: &str) -> bool {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return true;
    }
    profile.name.to_ascii_lowercase().contains(&needle)
        || profile.path.to_ascii_lowercase().contains(&needle)
        || profile.driver.to_ascii_lowercase().contains(&needle)
        || driver_display_label(&profile.driver)
            .to_ascii_lowercase()
            .contains(&needle)
}

#[derive(Clone)]
pub struct ConnectionSwitcher {
    pub(super) popover: Popover,
    list_box: GtkBox,
    filter_entry: SearchEntry,
    close_button: Button,
    cached_profiles: Rc<RefCell<Vec<ConnectionProfile>>>,
    cached_active_key: Rc<RefCell<Option<String>>>,
    pub(super) on_select: ProfileCallback,
    pub(super) on_edit: ProfileCallback,
    pub(super) on_toggle_pin: PinCallback,
    pub(super) on_remove: KeyCallback,
}

type ProfileCallback = Rc<RefCell<Option<Rc<dyn Fn(&ConnectionProfile)>>>>;
type PinCallback = Rc<RefCell<Option<Rc<dyn Fn(&str, bool)>>>>;
type KeyCallback = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;

impl ConnectionSwitcher {
    pub fn build_and_attach(button: &MenuButton) -> Self {
        let root = GtkBox::new(Orientation::Vertical, 6);
        root.set_width_request(440);
        root.set_margin_start(8);
        root.set_margin_end(8);
        root.set_margin_top(8);
        root.set_margin_bottom(8);

        let header = GtkBox::new(Orientation::Horizontal, 4);
        let title = Label::new(Some("Connections"));
        title.add_css_class("heading");
        title.set_xalign(0.0);
        title.set_hexpand(true);

        let connect_button = Button::with_label("Connect");
        connect_button.add_css_class("flat");
        connect_button.set_action_name(Some("win.connect-database"));

        let open_button = Button::with_label("Open");
        open_button.add_css_class("flat");
        open_button.set_action_name(Some("win.open-connection"));

        let close_button = Button::with_label("Disconnect");
        close_button.add_css_class("flat");
        close_button.set_action_name(Some("win.close-database"));

        header.append(&title);
        header.append(&connect_button);
        header.append(&open_button);
        header.append(&close_button);

        let filter_entry = SearchEntry::new();
        filter_entry.set_placeholder_text(Some("Filter connections…"));
        filter_entry.set_visible(false);

        let list_box = GtkBox::new(Orientation::Vertical, 2);
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .max_content_height(300)
            .propagate_natural_height(true)
            .child(&list_box)
            .build();

        root.append(&header);
        root.append(&filter_entry);
        root.append(&Separator::new(Orientation::Horizontal));
        root.append(&scroll);

        let popover = Popover::new();
        popover.set_child(Some(&root));
        button.set_popover(Some(&popover));

        let popover_for_open = popover.clone();
        open_button.connect_clicked(move |_| popover_for_open.popdown());
        let popover_for_connect = popover.clone();
        connect_button.connect_clicked(move |_| popover_for_connect.popdown());
        let popover_for_close = popover.clone();
        close_button.connect_clicked(move |_| popover_for_close.popdown());

        let switcher = Self {
            popover,
            list_box,
            filter_entry,
            close_button,
            cached_profiles: Rc::new(RefCell::new(Vec::new())),
            cached_active_key: Rc::new(RefCell::new(None)),
            on_select: Rc::new(RefCell::new(None)),
            on_edit: Rc::new(RefCell::new(None)),
            on_toggle_pin: Rc::new(RefCell::new(None)),
            on_remove: Rc::new(RefCell::new(None)),
        };

        {
            let sw = switcher.clone();
            switcher.filter_entry.connect_search_changed(move |_| {
                sw.render_filtered();
            });
        }

        switcher
    }

    pub fn set_on_select(&self, handler: impl Fn(&ConnectionProfile) + 'static) {
        *self.on_select.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_edit(&self, handler: impl Fn(&ConnectionProfile) + 'static) {
        *self.on_edit.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_toggle_pin(&self, handler: impl Fn(&str, bool) + 'static) {
        *self.on_toggle_pin.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_remove(&self, handler: impl Fn(&str) + 'static) {
        *self.on_remove.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn refresh(&self, profiles: &[ConnectionProfile], active_key: Option<&str>) {
        self.close_button.set_visible(active_key.is_some());
        self.filter_entry.set_visible(profiles.len() > 3);
        *self.cached_profiles.borrow_mut() = profiles.to_vec();
        *self.cached_active_key.borrow_mut() = active_key.map(str::to_string);
        self.render_filtered();
    }

    fn render_filtered(&self) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }

        let profiles = self.cached_profiles.borrow();
        let active_key_borrow = self.cached_active_key.borrow();
        let active_key = active_key_borrow.as_deref();
        let query = self.filter_entry.text();

        if profiles.is_empty() {
            let empty = Label::new(Some("No recent connections yet."));
            empty.add_css_class("dim-label");
            empty.set_xalign(0.0);
            empty.set_margin_start(6);
            empty.set_margin_top(6);
            empty.set_margin_bottom(6);
            self.list_box.append(&empty);
            return;
        }

        let mut shown = 0usize;
        for profile in profiles.iter() {
            if !profile_matches_query(profile, &query) {
                continue;
            }
            shown += 1;
            self.list_box
                .append(&self.build_row(profile, active_key == Some(profile.key.as_str())));
        }

        if shown == 0 {
            let empty = Label::new(Some("No matching connection profiles."));
            empty.add_css_class("dim-label");
            empty.set_xalign(0.0);
            empty.set_margin_start(6);
            empty.set_margin_top(6);
            empty.set_margin_bottom(6);
            self.list_box.append(&empty);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::profile_matches_query;
    use crate::db::connections::ConnectionProfile;

    #[test]
    fn filters_connection_profiles_by_alias_path_or_driver() {
        let profile = ConnectionProfile {
            id: 1,
            key: "postgres://db.internal:5432/analytics".into(),
            name: "Prod Analytics".into(),
            path: "postgres://db.internal:5432/analytics".into(),
            driver: "postgres".into(),
            config_text: String::new(),
            pinned: false,
            last_opened_at: String::new(),
        };

        assert!(profile_matches_query(&profile, ""));
        assert!(profile_matches_query(&profile, "prod"));
        assert!(profile_matches_query(&profile, "postgresql"));
        assert!(profile_matches_query(&profile, "db.internal"));
        assert!(!profile_matches_query(&profile, "sqlite"));
        assert_eq!(super::driver_display_label("mysql"), "MySQL");
    }
}
