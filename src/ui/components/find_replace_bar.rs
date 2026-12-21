use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, Entry, Label, Orientation, SearchEntry, Separator, ToggleButton,
};
use sourceview5::prelude::*;
use sourceview5::{Buffer, SearchContext, SearchSettings, View};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct FindReplaceBar {
    pub root: GtkBox,
    pub(super) find_entry: SearchEntry,
    pub(super) replace_row: GtkBox,
    pub(super) replace_entry: Entry,
    pub(super) expand_replace_btn: ToggleButton,
    pub(super) match_label: Label,
    pub(super) prev_btn: Button,
    pub(super) next_btn: Button,
    pub(super) replace_btn: Button,
    pub(super) replace_all_btn: Button,
    pub(super) case_btn: ToggleButton,
    pub(super) word_btn: ToggleButton,
    pub(super) regex_btn: ToggleButton,
    pub(super) search_settings: SearchSettings,
    pub(super) active_target: Rc<RefCell<Option<(Buffer, View, SearchContext)>>>,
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
}
