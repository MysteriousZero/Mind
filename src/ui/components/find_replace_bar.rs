use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, Entry, Label, Orientation, SearchEntry, Separator, ToggleButton,
    gdk,
};
use sourceview5::prelude::*;
use sourceview5::{Buffer, SearchContext, SearchSettings, View};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct FindReplaceBar {
    pub root: GtkBox,
    find_entry: SearchEntry,
    replace_row: GtkBox,
    replace_entry: Entry,
    expand_replace_btn: ToggleButton,
    match_label: Label,
    prev_btn: Button,
    next_btn: Button,
    replace_btn: Button,
    replace_all_btn: Button,
    case_btn: ToggleButton,
    word_btn: ToggleButton,
    regex_btn: ToggleButton,
    search_settings: SearchSettings,
    active_target: Rc<RefCell<Option<(Buffer, View, SearchContext)>>>,
}

pub fn format_match_status(
    query_empty: bool,
    regex_err: Option<&str>,
    count: i32,
    pos: i32,
) -> (String, bool) {
    if query_empty {
        return (String::new(), false);
    }
    if let Some(err) = regex_err {
        return (format!("Invalid regex: {err}"), true);
    }
    if count < 0 {
        return ("Searching…".to_string(), false);
    }
    if count == 0 {
        return ("0 matches".to_string(), false);
    }
    if pos > 0 {
        (format!("{pos} of {count}"), false)
    } else {
        (format!("{count} matches"), false)
    }
}

impl FindReplaceBar {
    pub fn build() -> Self {
        let root = GtkBox::new(Orientation::Vertical, 4);
        root.add_css_class("find-replace-bar");
        root.set_visible(false);

        let search_settings = SearchSettings::new();
        search_settings.set_wrap_around(true);

        // Top row: Find
        let find_row = GtkBox::new(Orientation::Horizontal, 6);
        find_row.set_valign(Align::Center);

        let expand_replace_btn = ToggleButton::with_label("Replace");
        expand_replace_btn.add_css_class("flat");
        expand_replace_btn.add_css_class("find-option-btn");
        expand_replace_btn.set_tooltip_text(Some("Toggle replace controls"));

        let find_entry = SearchEntry::new();
        find_entry.set_placeholder_text(Some("Find in query…"));
        find_entry.set_hexpand(true);

        let match_label = Label::new(None);
        match_label.add_css_class("dim-label");
        match_label.add_css_class("caption");
        match_label.set_width_chars(12);
        match_label.set_xalign(0.0);

        let prev_btn = Button::new();
        prev_btn.set_child(Some(&icon::sized_image("chevron-left", 14)));
        prev_btn.set_tooltip_text(Some("Previous match (Shift+Enter)"));
        prev_btn.add_css_class("flat");
        prev_btn.add_css_class("find-option-btn");

        let next_btn = Button::new();
        next_btn.set_child(Some(&icon::sized_image("chevron-right", 14)));
        next_btn.set_tooltip_text(Some("Next match (Enter)"));
        next_btn.add_css_class("flat");
        next_btn.add_css_class("find-option-btn");

        let case_btn = ToggleButton::with_label("Aa");
        case_btn.add_css_class("flat");
        case_btn.add_css_class("find-option-btn");
        case_btn.set_tooltip_text(Some("Match case"));

        let word_btn = ToggleButton::with_label("\\b");
        word_btn.add_css_class("flat");
        word_btn.add_css_class("find-option-btn");
        word_btn.set_tooltip_text(Some("Match whole word"));

        let regex_btn = ToggleButton::with_label(".*");
        regex_btn.add_css_class("flat");
        regex_btn.add_css_class("find-option-btn");
        regex_btn.set_tooltip_text(Some("Regular expression"));

        let close_btn = Button::new();
        close_btn.set_child(Some(&icon::sized_image("x", 14)));
        close_btn.set_tooltip_text(Some("Close (Esc)"));
        close_btn.add_css_class("flat");
        close_btn.add_css_class("find-option-btn");

        find_row.append(&expand_replace_btn);
        find_row.append(&find_entry);
        find_row.append(&match_label);
        find_row.append(&prev_btn);
        find_row.append(&next_btn);
        find_row.append(&Separator::new(Orientation::Vertical));
        find_row.append(&case_btn);
        find_row.append(&word_btn);
        find_row.append(&regex_btn);
        find_row.append(&close_btn);

        // Bottom row: Replace
        let replace_row = GtkBox::new(Orientation::Horizontal, 6);
        replace_row.set_visible(false);

        let replace_spacer = Label::new(Some("With"));
        replace_spacer.add_css_class("dim-label");
        replace_spacer.add_css_class("caption");
        replace_spacer.set_width_chars(7);
        replace_spacer.set_xalign(1.0);

        let replace_entry = Entry::new();
        replace_entry.set_placeholder_text(Some("Replace with…"));
        replace_entry.set_hexpand(true);

        let replace_btn = Button::with_label("Replace");
        replace_btn.add_css_class("flat");
        replace_btn.add_css_class("find-option-btn");
        replace_btn.set_tooltip_text(Some("Replace current match (Enter)"));

        let replace_all_btn = Button::with_label("Replace All");
        replace_all_btn.add_css_class("flat");
        replace_all_btn.add_css_class("find-option-btn");
        replace_all_btn.set_tooltip_text(Some("Replace all matches in active tab"));

        replace_row.append(&replace_spacer);
        replace_row.append(&replace_entry);
        replace_row.append(&replace_btn);
        replace_row.append(&replace_all_btn);

        root.append(&find_row);
        root.append(&replace_row);

        let bar = Self {
            root,
            find_entry,
            replace_row,
            replace_entry,
            expand_replace_btn,
            match_label,
            prev_btn,
            next_btn,
            replace_btn,
            replace_all_btn,
            case_btn,
            word_btn,
            regex_btn,
            search_settings,
            active_target: Rc::new(RefCell::new(None)),
        };

        bar.wire_signals(&close_btn);
        bar
    }

    fn wire_signals(&self, close_btn: &Button) {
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

    pub fn open(&self, with_replace: bool) {
        self.expand_replace_btn.set_active(with_replace);
        self.replace_row.set_visible(with_replace);
        self.root.set_visible(true);

        if let Some((buffer, _, ctx)) = self.active_target.borrow().as_ref() {
            ctx.set_highlight(true);
            if let Some((start, end)) = buffer.selection_bounds() {
                let selected = buffer.text(&start, &end, false);
                let s = selected.as_str();
                if !s.is_empty() && !s.contains('\n') && !s.contains('\r') {
                    self.find_entry.set_text(s);
                }
            }
        }

        self.update_status();
        self.find_entry.grab_focus();
        self.find_entry.select_region(0, -1);
    }

    pub fn close_bar(&self) {
        self.root.set_visible(false);
        if let Some((_, view, ctx)) = self.active_target.borrow().as_ref() {
            ctx.set_highlight(false);
            view.grab_focus();
        }
    }

    pub fn set_target(&self, target: Option<(Buffer, View)>) {
        if let Some((_, _, old_ctx)) = self.active_target.borrow_mut().take() {
            old_ctx.set_highlight(false);
        }

        let Some((buffer, view)) = target else {
            self.update_status();
            return;
        };

        let ctx = SearchContext::new(&buffer, Some(&self.search_settings));
        ctx.set_highlight(self.root.is_visible());

        {
            let bar = self.clone();
            ctx.connect_occurrences_count_notify(move |_| {
                bar.update_status();
            });
        }
        {
            let bar = self.clone();
            ctx.connect_regex_error_notify(move |_| {
                bar.update_status();
            });
        }

        *self.active_target.borrow_mut() = Some((buffer, view, ctx));
        self.update_status();
    }

    fn find_from_cursor_or_start(&self) {
        let Some((buffer, view, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let start = if let Some((sel_start, _)) = buffer.selection_bounds() {
            sel_start
        } else {
            buffer.iter_at_mark(&buffer.get_insert())
        };
        if let Some((mut m_start, m_end, _wrapped)) = ctx.forward(&start) {
            buffer.select_range(&m_start, &m_end);
            view.scroll_to_iter(&mut m_start, 0.2, false, 0.0, 0.0);
        }
        self.update_status();
    }

    pub fn find_next(&self) {
        let Some((buffer, view, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let start = if let Some((_, sel_end)) = buffer.selection_bounds() {
            sel_end
        } else {
            buffer.iter_at_mark(&buffer.get_insert())
        };
        if let Some((mut m_start, m_end, _wrapped)) = ctx.forward(&start) {
            buffer.select_range(&m_start, &m_end);
            view.scroll_to_iter(&mut m_start, 0.2, false, 0.0, 0.0);
        }
        self.update_status();
    }

    pub fn find_previous(&self) {
        let Some((buffer, view, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let start = if let Some((sel_start, _)) = buffer.selection_bounds() {
            sel_start
        } else {
            buffer.iter_at_mark(&buffer.get_insert())
        };
        if let Some((mut m_start, m_end, _wrapped)) = ctx.backward(&start) {
            buffer.select_range(&m_start, &m_end);
            view.scroll_to_iter(&mut m_start, 0.2, false, 0.0, 0.0);
        }
        self.update_status();
    }

    fn replace_current(&self) {
        let Some((buffer, view, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let replacement = self.replace_entry.text().to_string();

        if let Some((mut start, mut end)) = buffer.selection_bounds()
            && ctx.occurrence_position(&start, &end) > 0
        {
            match ctx.replace(&mut start, &mut end, &replacement) {
                Ok(()) => {
                    if let Some((mut next_start, next_end, _)) = ctx.forward(&end) {
                        buffer.select_range(&next_start, &next_end);
                        view.scroll_to_iter(&mut next_start, 0.2, false, 0.0, 0.0);
                    }
                    self.update_status();
                }
                Err(error) => {
                    self.match_label.set_text(&format!("Error: {error}"));
                    self.match_label.add_css_class("error-label");
                }
            }
            return;
        }

        // Not currently positioned on a match: jump to next match first.
        self.find_next();
    }

    fn replace_all(&self) {
        let Some((_, _, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let replacement = self.replace_entry.text().to_string();
        match ctx.replace_all(&replacement) {
            Ok(_) => self.update_status(),
            Err(error) => {
                self.match_label.set_text(&format!("Error: {error}"));
                self.match_label.add_css_class("error-label");
            }
        }
    }

    fn update_status(&self) {
        let query_empty = self.find_entry.text().is_empty();
        let target_guard = self.active_target.borrow();
        let (has_target, text, is_error, has_matches) = match target_guard.as_ref() {
            Some((buffer, _, ctx)) => {
                let err_msg = ctx.regex_error().map(|e| e.message().to_string());
                let count = ctx.occurrences_count();
                let pos = if let Some((start, end)) = buffer.selection_bounds() {
                    ctx.occurrence_position(&start, &end)
                } else {
                    -1
                };
                let (label_text, is_err) =
                    format_match_status(query_empty, err_msg.as_deref(), count, pos);
                (true, label_text, is_err, count > 0 && !is_err)
            }
            None => (false, String::new(), false, false),
        };

        self.match_label.set_text(&text);
        if is_error {
            self.match_label.remove_css_class("dim-label");
            self.match_label.add_css_class("error-label");
        } else {
            self.match_label.remove_css_class("error-label");
            self.match_label.add_css_class("dim-label");
        }

        let nav_enabled = has_target && !query_empty && has_matches;
        self.prev_btn.set_sensitive(nav_enabled);
        self.next_btn.set_sensitive(nav_enabled);
        self.replace_btn.set_sensitive(nav_enabled);
        self.replace_all_btn.set_sensitive(nav_enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::format_match_status;

    #[test]
    fn formats_find_match_status_cleanly() {
        assert_eq!(format_match_status(true, None, 0, -1), ("".into(), false));
        assert_eq!(
            format_match_status(false, None, 0, -1),
            ("0 matches".into(), false)
        );
        assert_eq!(
            format_match_status(false, None, 5, -1),
            ("5 matches".into(), false)
        );
        assert_eq!(
            format_match_status(false, None, 5, 2),
            ("2 of 5".into(), false)
        );
        let (msg, is_err) = format_match_status(false, Some("unclosed group"), 0, -1);
        assert!(is_err);
        assert!(msg.contains("unclosed group"));
    }
}
