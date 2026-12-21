use super::edit_parser::{is_numeric_column_type, notify_edit_error, parse_edited_cell_value};
use super::inline_editor::{ActiveInlineEdit, ActiveMultilineEdit, InlineEditController};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator};
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, ColumnView, Entry, EventControllerFocus, EventControllerKey, InputPurpose,
    Stack, gdk, glib,
};

impl InlineEditController {
    pub fn wire_entry(&self, entry: &Entry, view: &ColumnView) {
        {
            let active_inline = self.active_inline.clone();
            let on_edit = self.on_edit.clone();
            let on_edit_error = self.on_edit_error.clone();
            let view_for_focus = view.clone();
            entry.connect_activate(move |target_entry| {
                let Some(snapshot) = active_inline.borrow().as_ref().and_then(|edit| {
                    if &edit.entry != target_entry {
                        return None;
                    }
                    Some((
                        edit.row_index,
                        edit.column_name.clone(),
                        edit.column_meta.clone(),
                        edit.locator.clone(),
                        edit.original_value.clone(),
                        edit.stack.clone(),
                    ))
                }) else {
                    return;
                };
                let (row_index, col_name, col_meta, locator, original_value, stack) = snapshot;
                let text = target_entry.text().to_string();

                match parse_edited_cell_value(&text, &original_value, col_meta.as_ref()) {
                    Ok(new_value) => {
                        active_inline.borrow_mut().take();
                        stack.set_visible_child_name("view");
                        view_for_focus.grab_focus();
                        if new_value != original_value
                            && let Some(cb) = on_edit.as_ref()
                        {
                            cb(row_index, locator, col_name, new_value);
                        }
                    }
                    Err(msg) => {
                        notify_edit_error(&on_edit_error, &msg);
                        target_entry.grab_focus();
                    }
                }
            });
        }

        {
            let key_ctrl = EventControllerKey::new();
            let active_inline = self.active_inline.clone();
            let entry_ref = entry.clone();
            let view_for_focus = view.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, _| {
                if key != gdk::Key::Escape {
                    return glib::Propagation::Proceed;
                }
                let matches_active = active_inline
                    .borrow()
                    .as_ref()
                    .is_some_and(|edit| edit.entry == entry_ref);
                if matches_active && let Some(edit) = active_inline.borrow_mut().take() {
                    edit.stack.set_visible_child_name("view");
                    view_for_focus.grab_focus();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            entry.add_controller(key_ctrl);
        }

        {
            let focus_ctrl = EventControllerFocus::new();
            let active_inline = self.active_inline.clone();
            let entry_ref = entry.clone();
            focus_ctrl.connect_leave(move |_| {
                let matches_active = active_inline
                    .borrow()
                    .as_ref()
                    .is_some_and(|edit| edit.entry == entry_ref);
                if matches_active && let Some(edit) = active_inline.borrow_mut().take() {
                    edit.stack.set_visible_child_name("view");
                }
            });
            entry.add_controller(focus_ctrl);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_edit(
        &self,
        container: &GtkBox,
        cell_box: &GtkBox,
        stack: &Stack,
        entry: &Entry,
        row_index: u32,
        column_name: String,
        column_meta: Option<ColumnMetadata>,
        locator: RowLocator,
        original_value: CellValue,
    ) {
        if matches!(original_value, CellValue::Bytes(_)) {
            notify_edit_error(&self.on_edit_error, "BLOB values cannot be edited inline.");
            return;
        }

        self.cancel_all();

        if let CellValue::Text(ref text) = original_value
            && text.contains('\n')
        {
            let rect = cell_box.compute_bounds(container).map(|b| {
                gdk::Rectangle::new(
                    b.x() as i32,
                    b.y() as i32,
                    b.width().max(1.0) as i32,
                    b.height().max(1.0) as i32,
                )
            });
            if let Some(bounds) = rect {
                self.multiline_popover.set_pointing_to(Some(&bounds));
                self.multiline_view.buffer().set_text(text);
                *self.active_multiline.borrow_mut() = Some(ActiveMultilineEdit {
                    row_index,
                    column_name,
                    column_meta,
                    locator,
                    original_value,
                });
                self.multiline_popover.popup();
                self.multiline_view.grab_focus();
            }
            return;
        }

        entry.set_placeholder_text(None);
        let (purpose, align) = match &original_value {
            CellValue::Null => {
                entry.set_text("");
                entry.set_placeholder_text(Some("NULL"));
                if is_numeric_column_type(column_meta.as_ref()) {
                    (InputPurpose::Number, 1.0)
                } else {
                    (InputPurpose::FreeForm, 0.0)
                }
            }
            CellValue::Integer(n) => {
                entry.set_text(&n.to_string());
                (InputPurpose::Number, 1.0)
            }
            CellValue::Float(f) => {
                entry.set_text(&f.to_string());
                (InputPurpose::Number, 1.0)
            }
            CellValue::Text(s) => {
                entry.set_text(s);
                (InputPurpose::FreeForm, 0.0)
            }
            CellValue::Bytes(_) => return,
        };
        entry.set_input_purpose(purpose);
        gtk::prelude::EditableExt::set_alignment(entry, align);

        *self.active_inline.borrow_mut() = Some(ActiveInlineEdit {
            row_index,
            column_name,
            column_meta,
            locator,
            original_value,
            stack: stack.clone(),
            entry: entry.clone(),
        });
        stack.set_visible_child_name("edit");
        entry.grab_focus();
        entry.select_region(0, -1);
    }
}
