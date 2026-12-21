use super::find_replace_bar::FindReplaceBar;
use gtk::Button;
use gtk::gdk;
use gtk::prelude::*;
use sourceview5::prelude::SearchSettingsExt;

impl FindReplaceBar {
    pub(super) fn wire_signals(&self, close_btn: &Button) {
        {
            let replace_row = self.replace_row.clone();
            self.expand_replace_btn.connect_toggled(move |btn| {
                replace_row.set_visible(btn.is_active());
            });
        }

        {
            let bar = self.clone();
            self.find_entry.connect_search_changed(move |entry| {
                let text = entry.text();
                if text.is_empty() {
                    bar.search_settings.set_search_text(None);
                } else {
                    bar.search_settings.set_search_text(Some(text.as_str()));
                }
                bar.update_status();
                if !text.is_empty() {
                    bar.find_from_cursor_or_start();
                }
            });
        }

        {
            let bar = self.clone();
            self.find_entry.connect_activate(move |_| {
                bar.find_next();
            });
        }

        {
            let key_ctrl = gtk::EventControllerKey::new();
            let bar = self.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, mods| {
                if key == gdk::Key::Return && mods.contains(gdk::ModifierType::SHIFT_MASK) {
                    bar.find_previous();
                    return gtk::glib::Propagation::Stop;
                }
                if key == gdk::Key::Escape {
                    bar.close_bar();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            });
            self.find_entry.add_controller(key_ctrl);
        }

        {
            let key_ctrl = gtk::EventControllerKey::new();
            let bar = self.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    bar.close_bar();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            });
            self.replace_entry.add_controller(key_ctrl);
        }

        {
            let bar = self.clone();
            self.replace_entry.connect_activate(move |_| {
                bar.replace_current();
            });
        }

        {
            let bar = self.clone();
            self.prev_btn.connect_clicked(move |_| bar.find_previous());
        }
        {
            let bar = self.clone();
            self.next_btn.connect_clicked(move |_| bar.find_next());
        }
        {
            let bar = self.clone();
            self.replace_btn
                .connect_clicked(move |_| bar.replace_current());
        }
        {
            let bar = self.clone();
            self.replace_all_btn
                .connect_clicked(move |_| bar.replace_all());
        }

        {
            let settings = self.search_settings.clone();
            let bar = self.clone();
            self.case_btn.connect_toggled(move |btn| {
                settings.set_case_sensitive(btn.is_active());
                bar.update_status();
            });
        }
        {
            let settings = self.search_settings.clone();
            let bar = self.clone();
            self.word_btn.connect_toggled(move |btn| {
                settings.set_at_word_boundaries(btn.is_active());
                bar.update_status();
            });
        }
        {
            let settings = self.search_settings.clone();
            let bar = self.clone();
            self.regex_btn.connect_toggled(move |btn| {
                settings.set_regex_enabled(btn.is_active());
                bar.update_status();
            });
        }

        {
            let bar = self.clone();
            close_btn.connect_clicked(move |_| bar.close_bar());
        }
    }
}
