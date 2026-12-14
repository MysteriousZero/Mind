use crate::db::history::{HistoryEntry, SavedQuery};
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, Label, ListBox, ListBoxRow, Orientation, ScrolledWindow,
    SelectionMode, Separator,
};
use std::cell::RefCell;
use std::rc::Rc;

pub type OpenSqlCallback = Rc<RefCell<Option<Rc<dyn Fn(Option<&str>, &str)>>>>;
pub type ClearHistoryCallback = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
pub type DeleteSavedCallback = Rc<RefCell<Option<Rc<dyn Fn(i64)>>>>;

#[derive(Clone)]
pub struct ResultsHistoryTabs {
    pub history_page: GtkBox,
    pub saved_page: GtkBox,
    history_list: ListBox,
    saved_list: ListBox,
    history_entries: Rc<RefCell<Vec<HistoryEntry>>>,
    saved_queries: Rc<RefCell<Vec<SavedQuery>>>,
    pub on_open_sql: OpenSqlCallback,
    pub on_clear_history: ClearHistoryCallback,
    pub on_delete_saved: DeleteSavedCallback,
}

impl ResultsHistoryTabs {
    pub fn build() -> Self {
        let on_open_sql: OpenSqlCallback = Rc::new(RefCell::new(None));
        let on_clear_history: ClearHistoryCallback = Rc::new(RefCell::new(None));
        let on_delete_saved: DeleteSavedCallback = Rc::new(RefCell::new(None));
        let history_entries: Rc<RefCell<Vec<HistoryEntry>>> = Rc::new(RefCell::new(Vec::new()));
        let saved_queries: Rc<RefCell<Vec<SavedQuery>>> = Rc::new(RefCell::new(Vec::new()));

        // History page
        let history_page = GtkBox::new(Orientation::Vertical, 0);
        let history_toolbar = GtkBox::new(Orientation::Horizontal, 8);
        history_toolbar.add_css_class("results-subbar");

        let history_hint = Label::new(Some("Double-click a query to open it in the editor"));
        history_hint.set_xalign(0.0);
        history_hint.set_hexpand(true);
        history_hint.add_css_class("dim-label");
        history_hint.add_css_class("caption");

        let clear_history_button = Button::with_label("Clear");
        clear_history_button.add_css_class("flat");

        history_toolbar.append(&history_hint);
        history_toolbar.append(&clear_history_button);

        let history_list = ListBox::new();
        history_list.set_selection_mode(SelectionMode::Single);
        history_list.set_activate_on_single_click(false);

        let history_scroll = ScrolledWindow::new();
        history_scroll.set_hexpand(true);
        history_scroll.set_vexpand(true);
        history_scroll.set_child(Some(&history_list));

        history_page.append(&history_toolbar);
        history_page.append(&Separator::new(Orientation::Horizontal));
        history_page.append(&history_scroll);

        // Saved queries page
        let saved_page = GtkBox::new(Orientation::Vertical, 0);
        let saved_toolbar = GtkBox::new(Orientation::Horizontal, 8);
        saved_toolbar.add_css_class("results-subbar");

        let saved_hint = Label::new(Some("Double-click a saved query to open it in the editor"));
        saved_hint.set_xalign(0.0);
        saved_hint.set_hexpand(true);
        saved_hint.add_css_class("dim-label");
        saved_hint.add_css_class("caption");

        let save_current_button = Button::with_label("Save Current…");
        save_current_button.add_css_class("flat");
        save_current_button.set_action_name(Some("win.save-query"));

        saved_toolbar.append(&saved_hint);
        saved_toolbar.append(&save_current_button);

        let saved_list = ListBox::new();
        saved_list.set_selection_mode(SelectionMode::Single);
        saved_list.set_activate_on_single_click(false);

        let saved_scroll = ScrolledWindow::new();
        saved_scroll.set_hexpand(true);
        saved_scroll.set_vexpand(true);
        saved_scroll.set_child(Some(&saved_list));

        saved_page.append(&saved_toolbar);
        saved_page.append(&Separator::new(Orientation::Horizontal));
        saved_page.append(&saved_scroll);

        {
            let on_open_sql = on_open_sql.clone();
            let entries = history_entries.clone();
            history_list.connect_row_activated(move |_, row| {
                let index = row.index();
                if index >= 0
                    && let Some(entry) = entries.borrow().get(index as usize).cloned()
                    && let Some(callback) = on_open_sql.borrow().as_ref()
                {
                    callback(Some(&entry.tab_title), &entry.sql);
                }
            });
        }

        {
            let on_open_sql = on_open_sql.clone();
            let queries = saved_queries.clone();
            saved_list.connect_row_activated(move |_, row| {
                let index = row.index();
                if index >= 0
                    && let Some(query) = queries.borrow().get(index as usize).cloned()
                    && let Some(callback) = on_open_sql.borrow().as_ref()
                {
                    callback(Some(&query.name), &query.sql);
                }
            });
        }

        {
            let on_clear_history = on_clear_history.clone();
            clear_history_button.connect_clicked(move |_| {
                if let Some(callback) = on_clear_history.borrow().as_ref() {
                    callback();
                }
            });
        }

        Self {
            history_page,
            saved_page,
            history_list,
            saved_list,
            history_entries,
            saved_queries,
            on_open_sql,
            on_clear_history,
            on_delete_saved,
        }
    }

    pub fn show_history_message(&self, message: &str) {
        self.history_entries.borrow_mut().clear();
        clear_list_box(&self.history_list);
        self.history_list.append(&empty_list_row(message));
    }

    pub fn show_saved_message(&self, message: &str) {
        self.saved_queries.borrow_mut().clear();
        clear_list_box(&self.saved_list);
        self.saved_list.append(&empty_list_row(message));
    }

    pub fn refresh_history(&self, entries: &[HistoryEntry]) {
        *self.history_entries.borrow_mut() = entries.to_vec();
        clear_list_box(&self.history_list);

        if entries.is_empty() {
            self.history_list
                .append(&empty_list_row("No queries executed yet."));
            return;
        }

        for entry in entries {
            let row_box = GtkBox::new(Orientation::Vertical, 2);
            row_box.set_margin_start(10);
            row_box.set_margin_end(10);
            row_box.set_margin_top(6);
            row_box.set_margin_bottom(6);

            let top_line = GtkBox::new(Orientation::Horizontal, 8);
            let sql_preview = single_line_preview(&entry.sql);
            let sql_label = Label::new(Some(&sql_preview));
            sql_label.set_xalign(0.0);
            sql_label.set_hexpand(true);
            sql_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            sql_label.add_css_class("monospace");

            let status_text = format!("{} · {} ms", entry.summary, entry.duration_ms);
            let status_label = Label::new(Some(&status_text));
            status_label.add_css_class("caption");
            if entry.status == "error" {
                status_label.add_css_class("error");
            } else {
                status_label.add_css_class("dim-label");
            }

            top_line.append(&sql_label);
            top_line.append(&status_label);

            let meta_label = Label::new(Some(&format!(
                "{} · {}",
                entry.executed_at, entry.tab_title
            )));
            meta_label.set_xalign(0.0);
            meta_label.add_css_class("dim-label");
            meta_label.add_css_class("caption");

            row_box.append(&top_line);
            row_box.append(&meta_label);

            let row = ListBoxRow::new();
            row.set_tooltip_text(Some(&entry.sql));
            row.set_child(Some(&row_box));
            self.history_list.append(&row);
        }
    }

    pub fn refresh_saved(&self, queries: &[SavedQuery]) {
        *self.saved_queries.borrow_mut() = queries.to_vec();
        clear_list_box(&self.saved_list);

        if queries.is_empty() {
            self.saved_list.append(&empty_list_row(
                "No saved queries yet. Press Ctrl+S to save one.",
            ));
            return;
        }

        for query in queries {
            let row_box = GtkBox::new(Orientation::Horizontal, 8);
            row_box.set_margin_start(10);
            row_box.set_margin_end(10);
            row_box.set_margin_top(6);
            row_box.set_margin_bottom(6);

            let text_col = GtkBox::new(Orientation::Vertical, 2);
            text_col.set_hexpand(true);

            let name_row = GtkBox::new(Orientation::Horizontal, 8);
            let name_label = Label::new(Some(&query.name));
            name_label.set_xalign(0.0);
            name_label.set_hexpand(true);
            name_label.add_css_class("heading");
            name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);

            let date_label = Label::new(Some(&query.created_at));
            date_label.add_css_class("dim-label");
            date_label.add_css_class("caption");

            name_row.append(&name_label);
            name_row.append(&date_label);

            let sql_label = Label::new(Some(&single_line_preview(&query.sql)));
            sql_label.set_xalign(0.0);
            sql_label.add_css_class("monospace");
            sql_label.add_css_class("dim-label");
            sql_label.set_ellipsize(gtk::pango::EllipsizeMode::End);

            text_col.append(&name_row);
            text_col.append(&sql_label);

            let delete_button = Button::new();
            delete_button.set_child(Some(&icon::sized_image("x", 12)));
            delete_button.set_tooltip_text(Some("Delete saved query"));
            delete_button.add_css_class("flat");
            delete_button.set_valign(Align::Center);

            let on_delete = self.on_delete_saved.clone();
            let query_id = query.id;
            delete_button.connect_clicked(move |_| {
                if let Some(callback) = on_delete.borrow().as_ref() {
                    callback(query_id);
                }
            });

            row_box.append(&text_col);
            row_box.append(&delete_button);

            let row = ListBoxRow::new();
            row.set_tooltip_text(Some(&query.sql));
            row.set_child(Some(&row_box));
            self.saved_list.append(&row);
        }
    }
}

fn clear_list_box(list: &ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

fn empty_list_row(message: &str) -> ListBoxRow {
    let label = Label::new(Some(message));
    label.set_xalign(0.0);
    label.add_css_class("dim-label");
    label.set_margin_start(12);
    label.set_margin_end(12);
    label.set_margin_top(10);
    label.set_margin_bottom(10);

    let row = ListBoxRow::new();
    row.set_activatable(false);
    row.set_selectable(false);
    row.set_child(Some(&label));
    row
}

fn single_line_preview(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}
