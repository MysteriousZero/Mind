use crate::db::metadata::ColumnMetadata;
use crate::db::query::CellValue;
use crate::ui::components::results::edit_parser::parse_edited_cell_value;
use gtk::prelude::*;
use gtk::{
    Align, ApplicationWindow, Box as GtkBox, Button, CheckButton, Entry, Label, Orientation,
    PolicyType, ScrolledWindow, Window,
};
use std::cell::RefCell;
use std::rc::Rc;

struct ColumnField {
    meta: ColumnMetadata,
    entry: Entry,
    null_check: CheckButton,
}

pub fn show_insert_row_dialog(
    parent: &ApplicationWindow,
    table_name: &str,
    columns: &[ColumnMetadata],
    on_submit: impl FnOnce(Vec<(String, CellValue)>) + 'static,
) {
    let dialog = Window::builder()
        .title(format!("Insert Row — {table_name}"))
        .transient_for(parent)
        .modal(true)
        .default_width(460)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 10);
    outer.set_margin_start(16);
    outer.set_margin_end(16);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);

    let form = GtkBox::new(Orientation::Vertical, 10);
    let mut fields = Vec::with_capacity(columns.len());
    let mut first_entry: Option<Entry> = None;

    for col in columns {
        let field_box = GtkBox::new(Orientation::Vertical, 4);

        let header = GtkBox::new(Orientation::Horizontal, 6);
        let name_label = Label::new(Some(&col.name));
        name_label.set_xalign(0.0);
        name_label.add_css_class("heading");

        let mut meta_parts = Vec::new();
        if !col.data_type.is_empty() {
            meta_parts.push(col.data_type.clone());
        }
        if col.primary_key_position > 0 {
            meta_parts.push("PK".to_string());
        }
        if col.not_null {
            meta_parts.push("NOT NULL".to_string());
        }
        if let Some(def) = col.default_value.as_deref() {
            meta_parts.push(format!("Default: {def}"));
        }
        let meta_label = Label::new(Some(&meta_parts.join(" · ")));
        meta_label.add_css_class("dim-label");
        meta_label.add_css_class("caption");
        meta_label.set_xalign(0.0);
        meta_label.set_hexpand(true);

        header.append(&name_label);
        header.append(&meta_label);

        let input_row = GtkBox::new(Orientation::Horizontal, 8);
        let entry = Entry::new();
        entry.set_hexpand(true);
        let placeholder = if col.primary_key_position > 0 {
            "Auto / primary key".to_string()
        } else if let Some(def) = col.default_value.as_deref() {
            format!("Leave empty for default ({def})")
        } else if !col.not_null {
            "Leave empty for default or check NULL".to_string()
        } else {
            "Required value".to_string()
        };
        entry.set_placeholder_text(Some(&placeholder));

        let null_check = CheckButton::with_label("NULL");
        let nullable = !col.not_null && col.primary_key_position == 0;
        null_check.set_sensitive(nullable);

        {
            let entry_for_toggle = entry.clone();
            null_check.connect_toggled(move |btn| {
                let is_null = btn.is_active();
                entry_for_toggle.set_sensitive(!is_null);
                if is_null {
                    entry_for_toggle.set_text("");
                }
            });
        }

        if first_entry.is_none() && col.primary_key_position == 0 {
            first_entry = Some(entry.clone());
        }

        input_row.append(&entry);
        input_row.append(&null_check);

        field_box.append(&header);
        field_box.append(&input_row);
        form.append(&field_box);

        fields.push(ColumnField {
            meta: col.clone(),
            entry,
            null_check,
        });
    }

    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .max_content_height(380)
        .propagate_natural_height(true)
        .child(&form)
        .build();

    let error_label = Label::new(None);
    error_label.add_css_class("error");
    error_label.set_xalign(0.0);
    error_label.set_wrap(true);
    error_label.set_visible(false);

    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(Align::End);
    let cancel_button = Button::with_label("Cancel");
    let insert_button = Button::with_label("Insert Row");
    insert_button.add_css_class("suggested-action");
    buttons.append(&cancel_button);
    buttons.append(&insert_button);

    outer.append(&scroll);
    outer.append(&error_label);
    outer.append(&buttons);
    dialog.set_child(Some(&outer));

    let dialog_for_cancel = dialog.clone();
    cancel_button.connect_clicked(move |_| dialog_for_cancel.close());

    let fields = Rc::new(fields);
    let on_submit = Rc::new(RefCell::new(Some(on_submit)));
    let perform_insert: Rc<dyn Fn()> = {
        let dialog = dialog.clone();
        let fields = fields.clone();
        let error_label = error_label.clone();
        let on_submit = on_submit.clone();
        Rc::new(move || {
            let mut values = Vec::new();
            for field in fields.iter() {
                if field.null_check.is_active() {
                    values.push((field.meta.name.clone(), CellValue::Null));
                    continue;
                }
                let raw = field.entry.text().to_string();
                if raw.is_empty() {
                    if field.meta.not_null
                        && field.meta.primary_key_position == 0
                        && field.meta.default_value.is_none()
                    {
                        error_label.set_text(&format!(
                            "Column '{}' is required (NOT NULL with no default).",
                            field.meta.name
                        ));
                        error_label.set_visible(true);
                        field.entry.grab_focus();
                        return;
                    }
                    continue;
                }
                match parse_edited_cell_value(
                    &raw,
                    &CellValue::Text(String::new()),
                    Some(&field.meta),
                ) {
                    Ok(val) => values.push((field.meta.name.clone(), val)),
                    Err(msg) => {
                        error_label.set_text(&msg);
                        error_label.set_visible(true);
                        field.entry.grab_focus();
                        return;
                    }
                }
            }

            if let Some(cb) = on_submit.borrow_mut().take() {
                cb(values);
            }
            dialog.close();
        })
    };

    {
        let perform = perform_insert.clone();
        insert_button.connect_clicked(move |_| perform());
    }
    for field in fields.iter() {
        let perform = perform_insert.clone();
        field.entry.connect_activate(move |_| perform());
    }

    dialog.present();
    if let Some(entry) = first_entry.or_else(|| fields.first().map(|f| f.entry.clone())) {
        entry.grab_focus();
    }
}
