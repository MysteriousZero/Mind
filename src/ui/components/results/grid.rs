use super::clipboard::{copy_to_clipboard, format_cell_raw};
use super::context_menu::{
    ContextMenuParams, active_row_position, get_row_values, install_context_menu,
    trigger_delete_selected,
};
use super::grid_columns::{GridColumnsCtx, build_grid_columns};
use super::inline_editor::{EditCellCallback, EditErrorCallback, InlineEditController};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, QueryResult, RowLocator, SortDirection};
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, ColumnView, ColumnViewSorter, EventControllerKey, Orientation, ScrolledWindow,
    SingleSelection, SortType,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub use super::context_menu::DeleteRowCallback;

#[derive(Default)]
pub struct GridEditConfig {
    pub columns_meta: Vec<ColumnMetadata>,
    pub row_locators: Vec<Option<RowLocator>>,
    pub editable: bool,
    pub read_only_reason: Option<String>,
    pub on_edit: EditCellCallback,
    pub on_delete: DeleteRowCallback,
    pub on_edit_error: EditErrorCallback,
}

#[derive(Clone)]
pub struct ResultsGridHandle {
    widget: GtkBox,
    store: gio::ListStore,
    selection: SingleSelection,
    row_locators: Rc<RefCell<Vec<Option<RowLocator>>>>,
    active_row: Rc<Cell<Option<u32>>>,
    cancel_active_edit: Rc<dyn Fn()>,
    delete_selected: Rc<dyn Fn()>,
}

impl ResultsGridHandle {
    pub fn widget(&self) -> &GtkBox {
        &self.widget
    }

    pub fn delete_selected_row(&self) {
        (self.delete_selected)();
    }

    pub fn update_row(&self, row_index: u32, values: Vec<CellValue>, locator: Option<RowLocator>) {
        (self.cancel_active_edit)();
        {
            let mut locators = self.row_locators.borrow_mut();
            if let Some(slot) = locators.get_mut(row_index as usize) {
                *slot = locator;
            }
        }
        if row_index < self.store.n_items() {
            self.store
                .splice(row_index, 1, &[glib::BoxedAnyObject::new(values)]);
            self.selection.set_selected(row_index);
            self.active_row.set(Some(row_index));
        }
    }
}

pub type SortCallback = Rc<dyn Fn(&str, SortDirection)>;

pub fn build(
    result: &QueryResult,
    table_name: Option<&str>,
    active_sort: Option<(&str, SortDirection)>,
    on_sort: Option<SortCallback>,
    edit_config: GridEditConfig,
) -> ResultsGridHandle {
    let container = GtkBox::new(Orientation::Vertical, 0);
    container.set_hexpand(true);
    container.set_vexpand(true);

    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    for row in &result.rows {
        store.append(&glib::BoxedAnyObject::new(row.clone()));
    }

    let selection = SingleSelection::new(Some(store.clone()));
    selection.set_autoselect(false);
    selection.set_can_unselect(true);

    let active_column: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let active_row: Rc<Cell<Option<u32>>> = Rc::new(Cell::new(None));
    let row_locators = Rc::new(RefCell::new(edit_config.row_locators));
    let columns_meta = Rc::new(edit_config.columns_meta);
    let editable = edit_config.editable;
    let read_only_reason = Rc::new(edit_config.read_only_reason);
    let has_edit_handler = edit_config.on_edit.is_some();
    let on_edit = edit_config.on_edit;
    let on_delete = edit_config.on_delete;
    let on_edit_error = edit_config.on_edit_error;

    {
        let active_row = active_row.clone();
        selection.connect_selected_notify(move |sel| {
            let pos = sel.selected();
            active_row.set((pos != gtk::INVALID_LIST_POSITION).then_some(pos));
        });
    }

    let popover = install_context_menu(ContextMenuParams {
        container: &container,
        selection: &selection,
        active_column: &active_column,
        active_row: &active_row,
        columns: &result.columns,
        table_name,
        columns_meta: &columns_meta,
        row_locators: &row_locators,
        editable,
        read_only_reason: &read_only_reason,
        on_edit: &on_edit,
        on_delete: &on_delete,
        on_edit_error: &on_edit_error,
    });

    let view = ColumnView::new(Some(selection.clone()));
    view.add_css_class("results-table");
    view.set_show_row_separators(true);
    view.set_show_column_separators(true);
    view.set_hexpand(true);
    view.set_vexpand(true);

    let edit_controller =
        InlineEditController::new(&container, &view, on_edit, on_edit_error.clone());

    {
        let popover_destroy = popover.clone();
        let edit_destroy = edit_controller.clone();
        container.connect_destroy(move |_| {
            popover_destroy.unparent();
            edit_destroy.unparent();
        });
    }

    let column_widgets = build_grid_columns(
        result,
        GridColumnsCtx {
            view: view.clone(),
            container: container.clone(),
            selection: selection.clone(),
            popover: popover.clone(),
            active_column: active_column.clone(),
            active_row: active_row.clone(),
            row_locators: row_locators.clone(),
            editable,
            has_edit_handler,
            has_sort: on_sort.is_some(),
            read_only_reason: read_only_reason.clone(),
            on_edit_error: on_edit_error.clone(),
            edit_controller: edit_controller.clone(),
            columns_meta: columns_meta.to_vec(),
        },
    );

    if let Some((sort_col, sort_dir)) = active_sort
        && let Some((_, column)) = column_widgets.iter().find(|(name, _)| name == sort_col)
    {
        let order = match sort_dir {
            SortDirection::Asc => SortType::Ascending,
            SortDirection::Desc => SortType::Descending,
        };
        view.sort_by_column(Some(column), order);
    }

    if let Some(on_sort) = on_sort
        && let Some(sorter) = view.sorter().and_downcast::<ColumnViewSorter>()
    {
        sorter.connect_changed(move |sorter, _| {
            let Some(primary_col) = sorter.primary_sort_column() else {
                return;
            };
            let Some((col_name, _)) = column_widgets.iter().find(|(_, col)| col == &primary_col)
            else {
                return;
            };
            let dir = match sorter.primary_sort_order() {
                SortType::Descending => SortDirection::Desc,
                _ => SortDirection::Asc,
            };
            on_sort(col_name, dir);
        });
    }

    let key_controller = EventControllerKey::new();
    {
        let selection = selection.clone();
        let active_column = active_column.clone();
        let active_row = active_row.clone();
        let row_locators = row_locators.clone();
        let read_only_reason = read_only_reason.clone();
        let on_delete = on_delete.clone();
        let on_edit_error = on_edit_error.clone();
        let edit_ctrl = edit_controller.clone();

        key_controller.connect_key_pressed(move |_, key, _, modifiers| {
            let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            let no_mods = !modifiers.intersects(
                gdk::ModifierType::CONTROL_MASK
                    | gdk::ModifierType::ALT_MASK
                    | gdk::ModifierType::SHIFT_MASK
                    | gdk::ModifierType::SUPER_MASK,
            );

            if ctrl && matches!(key, gdk::Key::c | gdk::Key::C) {
                if let Some(pos) = active_row_position(&active_row, &selection)
                    && let Some(row) = get_row_values(&selection, pos)
                    && let Some(value) = row.get(active_column.get())
                {
                    copy_to_clipboard(&format_cell_raw(value));
                    return glib::Propagation::Stop;
                }
            } else if no_mods && key == gdk::Key::Delete && !edit_ctrl.is_editing() && editable {
                trigger_delete_selected(
                    &selection,
                    &active_row,
                    &row_locators,
                    editable,
                    read_only_reason.as_ref(),
                    &on_delete,
                    &on_edit_error,
                );
                return glib::Propagation::Stop;
            }

            glib::Propagation::Proceed
        });
    }
    view.add_controller(key_controller);

    let scrolled = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&view)
        .build();

    container.append(&scrolled);

    let cancel_active_edit: Rc<dyn Fn()> = Rc::new(move || {
        edit_controller.cancel_all();
    });

    let delete_selected: Rc<dyn Fn()> = {
        let selection = selection.clone();
        let active_row = active_row.clone();
        let row_locators = row_locators.clone();
        let read_only_reason = read_only_reason.clone();
        Rc::new(move || {
            trigger_delete_selected(
                &selection,
                &active_row,
                &row_locators,
                editable,
                read_only_reason.as_ref(),
                &on_delete,
                &on_edit_error,
            );
        })
    };

    ResultsGridHandle {
        widget: container,
        store,
        selection,
        row_locators,
        active_row,
        cancel_active_edit,
        delete_selected,
    }
}
