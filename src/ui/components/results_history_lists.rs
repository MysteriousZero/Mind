use super::results_history::ResultsHistoryTabs;
use crate::db::history::SavedQuery;
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, Label, ListBox, ListBoxRow, Orientation};

impl ResultsHistoryTabs {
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

pub(super) fn clear_list_box(list: &ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

pub(super) fn empty_list_row(message: &str) -> ListBoxRow {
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

pub(super) fn single_line_preview(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}
