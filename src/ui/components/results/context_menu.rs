use super::clipboard::{
    copy_to_clipboard, format_cell_raw, format_row_csv, format_row_insert, format_row_tsv,
};
use super::edit_parser::notify_edit_error;
use super::inline_editor::{EditCellCallback, EditErrorCallback};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{Box as GtkBox, PopoverMenu, PositionType, SingleSelection};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub type DeleteRowCallback = Option<Rc<dyn Fn(u32, RowLocator)>>;

pub(super) struct ContextMenuParams<'a> {
    pub container: &'a GtkBox,
    pub selection: &'a SingleSelection,
    pub active_column: &'a Rc<Cell<usize>>,
    pub active_row: &'a Rc<Cell<Option<u32>>>,
    pub columns: &'a [String],
    pub table_name: Option<&'a str>,
    pub columns_meta: &'a Rc<Vec<ColumnMetadata>>,
    pub row_locators: &'a Rc<RefCell<Vec<Option<RowLocator>>>>,
    pub editable: bool,
    pub read_only_reason: &'a Rc<Option<String>>,
    pub on_edit: &'a EditCellCallback,
    pub on_delete: &'a DeleteRowCallback,
    pub on_edit_error: &'a EditErrorCallback,
}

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

pub(super) fn install_context_menu(params: ContextMenuParams<'_>) -> PopoverMenu {
    let ContextMenuParams {
        container,
        selection,
        active_column,
        active_row,
        columns,
        table_name,
        columns_meta,
        row_locators,
        editable,
        read_only_reason,
        on_edit,
        on_delete,
        on_edit_error,
    } = params;

    let menu_model = gio::Menu::new();
    let cell_section = gio::Menu::new();
    cell_section.append(Some("Copy Cell"), Some("grid.copy-cell"));
    cell_section.append(Some("Inspect / Edit JSON…"), Some("grid.inspect-json"));
    if table_name.is_some() && editable {
        cell_section.append(Some("Set Cell to NULL"), Some("grid.set-cell-null"));
    }
    menu_model.append_section(None, &cell_section);

    let row_section = gio::Menu::new();
    row_section.append(Some("Copy Row (TSV)"), Some("grid.copy-row-tsv"));
    row_section.append(Some("Copy Row (CSV)"), Some("grid.copy-row-csv"));
    row_section.append(Some("Copy as INSERT"), Some("grid.copy-row-insert"));
    if table_name.is_some() && editable {
        row_section.append(Some("Delete Row"), Some("grid.delete-row"));
    }
    menu_model.append_section(None, &row_section);

    let popover = PopoverMenu::from_model(Some(&menu_model));
    popover.set_has_arrow(false);
    popover.set_position(PositionType::Bottom);
    popover.set_parent(container);

    let action_group = gio::SimpleActionGroup::new();
    {
        let action = gio::SimpleAction::new("copy-cell", None);
        let selection = selection.clone();
        let active_column = active_column.clone();
        let active_row = active_row.clone();
        action.connect_activate(move |_, _| {
            if let Some(pos) = active_row_position(&active_row, &selection)
                && let Some(row) = get_row_values(&selection, pos)
                && let Some(value) = row.get(active_column.get())
            {
                copy_to_clipboard(&format_cell_raw(value));
            }
        });
        action_group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("inspect-json", None);
        let container_ref = container.clone();
        let selection = selection.clone();
        let active_column = active_column.clone();
        let active_row = active_row.clone();
        let columns = columns.to_vec();
        let row_locators = row_locators.clone();
        let on_edit = on_edit.clone();
        let on_edit_error = on_edit_error.clone();
        let can_save = table_name.is_some() && editable;
        action.connect_activate(move |_, _| {
            let Some(pos) = active_row_position(&active_row, &selection) else {
                return;
            };
            let Some(row) = get_row_values(&selection, pos) else {
                return;
            };
            let col_idx = active_column.get();
            let Some(value) = row.get(col_idx) else {
                return;
            };
            let col_name = columns
                .get(col_idx)
                .cloned()
                .unwrap_or_else(|| "field".into());
            let col_name_save = col_name.clone();
            let locator = row_locators
                .borrow()
                .get(pos as usize)
                .and_then(|l| l.clone());
            let editable_cell = can_save
                && col_name != "_id"
                && locator.is_some()
                && !matches!(value, CellValue::Bytes(_));
            let orig_value = value.clone();
            show_json_cell_dialog(&container_ref, &col_name, value, editable_cell, {
                let on_edit = on_edit.clone();
                let on_edit_error = on_edit_error.clone();
                move |new_text| {
                    let Some(loc) = locator.clone() else {
                        notify_edit_error(&on_edit_error, "Row locator missing.");
                        return;
                    };
                    let typed_value = match &orig_value {
                        CellValue::Null if new_text.trim().eq_ignore_ascii_case("NULL") => {
                            CellValue::Null
                        }
                        CellValue::Integer(_) => new_text
                            .trim()
                            .parse::<i64>()
                            .map(CellValue::Integer)
                            .unwrap_or(CellValue::Text(new_text)),
                        CellValue::Float(_) => new_text
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|f| f.is_finite())
                            .map(CellValue::Float)
                            .unwrap_or(CellValue::Text(new_text)),
                        CellValue::Bytes(_) => return,
                        _ => CellValue::Text(new_text),
                    };
                    if let Some(cb) = on_edit.as_ref() {
                        cb(pos, loc, col_name_save.clone(), typed_value);
                    }
                }
            });
        });
        action_group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("copy-row-tsv", None);
        let selection = selection.clone();
        let active_row = active_row.clone();
        action.connect_activate(move |_, _| {
            if let Some(pos) = active_row_position(&active_row, &selection)
                && let Some(row) = get_row_values(&selection, pos)
            {
                copy_to_clipboard(&format_row_tsv(&row));
            }
        });
        action_group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("copy-row-csv", None);
        let selection = selection.clone();
        let active_row = active_row.clone();
        action.connect_activate(move |_, _| {
            if let Some(pos) = active_row_position(&active_row, &selection)
                && let Some(row) = get_row_values(&selection, pos)
            {
                copy_to_clipboard(&format_row_csv(&row));
            }
        });
        action_group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("copy-row-insert", None);
        let selection = selection.clone();
        let active_row = active_row.clone();
        let columns = columns.to_vec();
        let insert_table = table_name.unwrap_or("table_name").to_string();
        action.connect_activate(move |_, _| {
            if let Some(pos) = active_row_position(&active_row, &selection)
                && let Some(row) = get_row_values(&selection, pos)
            {
                copy_to_clipboard(&format_row_insert(&insert_table, &columns, &row));
            }
        });
        action_group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("set-cell-null", None);
        let selection = selection.clone();
        let active_column = active_column.clone();
        let active_row = active_row.clone();
        let columns = columns.to_vec();
        let columns_meta = columns_meta.clone();
        let row_locators = row_locators.clone();
        let read_only_reason = read_only_reason.clone();
        let on_edit = on_edit.clone();
        let on_edit_error = on_edit_error.clone();
        action.connect_activate(move |_, _| {
            if !editable {
                let msg = read_only_reason
                    .as_deref()
                    .unwrap_or("This result set is read-only.");
                notify_edit_error(&on_edit_error, msg);
                return;
            }
            let Some(pos) = active_row_position(&active_row, &selection) else {
                return;
            };
            let col_idx = active_column.get();
            let Some(col_name) = columns.get(col_idx).cloned() else {
                return;
            };
            if let Some(meta) = columns_meta.get(col_idx) {
                if meta.primary_key_position > 0 {
                    notify_edit_error(&on_edit_error, "Primary key column cannot be set to NULL.");
                    return;
                }
                if meta.not_null {
                    notify_edit_error(
                        &on_edit_error,
                        &format!("Column '{col_name}' has a NOT NULL constraint."),
                    );
                    return;
                }
            }
            let Some(locator) = row_locators
                .borrow()
                .get(pos as usize)
                .and_then(|loc| loc.clone())
            else {
                notify_edit_error(
                    &on_edit_error,
                    "This row cannot be edited because it has no primary key or rowid.",
                );
                return;
            };
            if let Some(row) = get_row_values(&selection, pos)
                && row.get(col_idx) == Some(&CellValue::Null)
            {
                return;
            }
            if let Some(callback) = on_edit.as_ref() {
                callback(pos, locator, col_name, CellValue::Null);
            }
        });
        action_group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("delete-row", None);
        let selection = selection.clone();
        let active_row = active_row.clone();
        let row_locators = row_locators.clone();
        let read_only_reason = read_only_reason.clone();
        let on_delete = on_delete.clone();
        let on_edit_error = on_edit_error.clone();
        action.connect_activate(move |_, _| {
            trigger_delete_selected(
                &selection,
                &active_row,
                &row_locators,
                editable,
                read_only_reason.as_ref(),
                &on_delete,
                &on_edit_error,
            );
        });
        action_group.add_action(&action);
    }
    container.insert_action_group("grid", Some(&action_group));

    popover
}

fn show_json_cell_dialog(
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
