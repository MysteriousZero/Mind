use super::clipboard::format_cell_raw;
use super::edit_parser::notify_edit_error;
use super::grid::DeleteRowCallback;
use super::inline_editor::EditErrorCallback;
use crate::db::query::{CellValue, RowLocator};
use gtk::prelude::*;
use gtk::{Box as GtkBox, SingleSelection, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(super) fn active_row_position(
    active_row: &Cell<Option<u32>>,
    selection: &SingleSelection,
) -> Option<u32> {
    active_row.get().or_else(|| {
        let selected = selection.selected();
        (selected != gtk::INVALID_LIST_POSITION).then_some(selected)
    })
}

pub(super) fn get_row_values(selection: &SingleSelection, pos: u32) -> Option<Vec<CellValue>> {
    selection
        .item(pos)
        .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        .map(|obj| obj.borrow::<Vec<CellValue>>().clone())
}

pub(super) fn trigger_delete_selected(
    selection: &SingleSelection,
    active_row: &Cell<Option<u32>>,
    row_locators: &RefCell<Vec<Option<RowLocator>>>,
    editable: bool,
    read_only_reason: &Option<String>,
    on_delete: &DeleteRowCallback,
    on_edit_error: &EditErrorCallback,
) {
    if !editable {
        let msg = read_only_reason
            .as_deref()
            .unwrap_or("This result set is read-only.");
        notify_edit_error(on_edit_error, msg);
        return;
    }
    let Some(pos) = active_row_position(active_row, selection) else {
        notify_edit_error(on_edit_error, "Select a row to delete.");
        return;
    };
    let Some(locator) = row_locators
        .borrow()
        .get(pos as usize)
        .and_then(|loc| loc.clone())
    else {
        notify_edit_error(
            on_edit_error,
            "Selected row cannot be deleted because it has no primary key or rowid.",
        );
        return;
    };
    if let Some(callback) = on_delete.as_ref() {
        callback(pos, locator);
    }
}

pub(super) fn show_json_cell_dialog(
    anchor: &GtkBox,
    column_name: &str,
    value: &CellValue,
    editable: bool,
    on_save: impl FnOnce(String) + 'static,
) {
    let parent = anchor.root().and_downcast::<gtk::Window>();
    let dialog = gtk::Window::builder()
        .title(format!("Field: {column_name}"))
        .modal(true)
        .default_width(520)
        .default_height(360)
        .build();
    if let Some(ref win) = parent {
        dialog.set_transient_for(Some(win));
    }

    let raw = format_cell_raw(value);
    let formatted = serde_json::from_str::<serde_json::Value>(&raw)
        .and_then(|v| serde_json::to_string_pretty(&v))
        .unwrap_or(raw);

    let outer = GtkBox::new(gtk::Orientation::Vertical, 10);
    outer.set_margin_start(14);
    outer.set_margin_end(14);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);

    let text_view = gtk::TextView::new();
    text_view.set_monospace(true);
    text_view.set_editable(editable);
    text_view.set_wrap_mode(gtk::WrapMode::WordChar);
    text_view.buffer().set_text(&formatted);

    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .child(&text_view)
        .build();
    outer.append(&scroll);

    let footer = GtkBox::new(gtk::Orientation::Horizontal, 8);
    let spacer = GtkBox::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let close_btn = gtk::Button::with_label(if editable { "Cancel" } else { "Close" });
    footer.append(&spacer);
    footer.append(&close_btn);

    if editable {
        let save_btn = gtk::Button::with_label("Save");
        save_btn.add_css_class("suggested-action");
        footer.append(&save_btn);
        let on_save = Rc::new(RefCell::new(Some(on_save)));
        let dlg = dialog.clone();
        let buf = text_view.buffer();
        save_btn.connect_clicked(move |_| {
            let text = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            dlg.close();
            if let Some(cb) = on_save.borrow_mut().take() {
                cb(text);
            }
        });
    }

    let dlg_close = dialog.clone();
    close_btn.connect_clicked(move |_| dlg_close.close());
    outer.append(&footer);
    dialog.set_child(Some(&outer));
    dialog.present();
}
