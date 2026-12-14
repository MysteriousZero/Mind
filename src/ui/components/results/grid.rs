use super::clipboard::{copy_to_clipboard, format_cell_raw};
use super::context_menu::{
    ContextMenuParams, active_row_position, get_row_values, install_context_menu,
    trigger_delete_selected,
};
use super::edit_parser::notify_edit_error;
use super::inline_editor::{EditCellCallback, EditErrorCallback, InlineEditController};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, QueryResult, RowLocator, SortDirection};
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::graphene;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, ColumnView, ColumnViewColumn, ColumnViewSorter, CustomSorter, Entry,
    EventControllerKey, GestureClick, Label, ListItem, Orientation, Ordering, ScrolledWindow,
    SignalListItemFactory, SingleSelection, SortType, Stack,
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

    pub fn update_row(
        &self,
        row_index: u32,
        values: Vec<CellValue>,
        locator: Option<RowLocator>,
    ) {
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

pub fn build(
    result: &QueryResult,
    table_name: Option<&str>,
    active_sort: Option<(&str, SortDirection)>,
    on_sort: Option<Rc<dyn Fn(&str, SortDirection)>>,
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

    let edit_controller = InlineEditController::new(
        &container,
        &view,
        on_edit,
        on_edit_error.clone(),
    );

    {
        let popover_destroy = popover.clone();
        let edit_destroy = edit_controller.clone();
        container.connect_destroy(move |_| {
            popover_destroy.unparent();
            edit_destroy.unparent();
        });
    }

    let mut column_widgets: Vec<(String, ColumnViewColumn)> =
        Vec::with_capacity(result.columns.len());

    for (column_index, column_name) in result.columns.iter().enumerate() {
        let factory = SignalListItemFactory::new();
        let column_name_owned = column_name.clone();
        let column_meta = columns_meta.get(column_index).cloned();

        {
            let active_column = active_column.clone();
            let active_row = active_row.clone();
            let selection = selection.clone();
            let popover = popover.clone();
            let container_for_coords = container.clone();
            let view_for_entry = view.clone();
            let row_locators = row_locators.clone();
            let read_only_reason = read_only_reason.clone();
            let on_edit_error = on_edit_error.clone();
            let edit_ctrl = edit_controller.clone();

            factory.connect_setup(move |_, item| {
                let Some(item) = item.downcast_ref::<ListItem>() else {
                    return;
                };

                let cell_box = GtkBox::new(Orientation::Horizontal, 0);
                cell_box.set_hexpand(true);

                let cell_stack = Stack::new();
                cell_stack.set_hexpand(true);
                cell_stack.set_hhomogeneous(false);
                cell_stack.set_vhomogeneous(false);

                let label = Label::new(None);
                label.set_xalign(0.0);
                label.set_hexpand(true);
                label.set_single_line_mode(true);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_margin_start(8);
                label.set_margin_end(8);
                label.set_margin_top(6);
                label.set_margin_bottom(6);

                let entry = Entry::new();
                entry.add_css_class("cell-inline-editor");
                entry.set_has_frame(false);
                entry.set_hexpand(true);
                edit_ctrl.wire_entry(&entry, &view_for_entry);

                cell_stack.add_named(&label, Some("view"));
                cell_stack.add_named(&entry, Some("edit"));
                cell_stack.set_visible_child_name("view");
                cell_box.append(&cell_stack);

                let click = GestureClick::builder().button(0).build();
                let item_weak = item.downgrade();
                let active_column = active_column.clone();
                let active_row = active_row.clone();
                let selection = selection.clone();
                let popover = popover.clone();
                let container_for_coords = container_for_coords.clone();
                let cell_box_for_coords = cell_box.clone();
                let row_locators = row_locators.clone();
                let read_only_reason = read_only_reason.clone();
                let on_edit_error = on_edit_error.clone();
                let edit_ctrl = edit_ctrl.clone();
                let cell_stack_for_click = cell_stack;
                let entry_for_click = entry;
                let column_name_for_click = column_name_owned.clone();
                let column_meta_for_click = column_meta.clone();

                click.connect_pressed(move |gesture, n_press, x, y| {
                    let Some(list_item) = item_weak.upgrade() else {
                        return;
                    };
                    let pos = list_item.position();
                    if pos == gtk::INVALID_LIST_POSITION {
                        return;
                    }

                    active_column.set(column_index);
                    active_row.set(Some(pos));

                    if gesture.current_button() != gdk::BUTTON_PRIMARY {
                        selection.set_selected(pos);
                    }

                    if gesture.current_button() == gdk::BUTTON_SECONDARY {
                        let point = graphene::Point::new(x as f32, y as f32);
                        if let Some(target_pt) =
                            cell_box_for_coords.compute_point(&container_for_coords, &point)
                        {
                            popover.set_pointing_to(Some(&gdk::Rectangle::new(
                                target_pt.x() as i32,
                                target_pt.y() as i32,
                                1,
                                1,
                            )));
                            popover.popup();
                        }
                        return;
                    }

                    if gesture.current_button() == gdk::BUTTON_PRIMARY && n_press == 2 {
                        if !has_edit_handler && read_only_reason.is_none() {
                            return;
                        }
                        if !editable {
                            let reason = read_only_reason
                                .as_deref()
                                .unwrap_or("This table is read-only and cannot be edited inline.");
                            notify_edit_error(&on_edit_error, reason);
                            return;
                        }

                        let Some(row_values) = get_row_values(&selection, pos) else {
                            return;
                        };
                        let Some(original_value) = row_values.get(column_index).cloned() else {
                            return;
                        };
                        let locator = row_locators
                            .borrow()
                            .get(pos as usize)
                            .and_then(|item| item.clone());
                        let Some(locator) = locator else {
                            notify_edit_error(
                                &on_edit_error,
                                "This row cannot be uniquely identified for editing.",
                            );
                            return;
                        };

                        edit_ctrl.begin_edit(
                            &container_for_coords,
                            &cell_box_for_coords,
                            &cell_stack_for_click,
                            &entry_for_click,
                            pos,
                            column_name_for_click.clone(),
                            column_meta_for_click.clone(),
                            locator,
                            original_value,
                        );
                    }
                });
                cell_box.add_controller(click);

                item.set_child(Some(&cell_box));
            });
        }

        {
            let edit_ctrl = edit_controller.clone();
            factory.connect_bind(move |_, item| {
                let Some(item) = item.downcast_ref::<ListItem>() else {
                    return;
                };
                let Some(cell_box) = item.child().and_downcast::<GtkBox>() else {
                    return;
                };
                let Some(cell_stack) = cell_box.first_child().and_downcast::<Stack>() else {
                    return;
                };
                let Some(label) = cell_stack.child_by_name("view").and_downcast::<Label>() else {
                    return;
                };

                edit_ctrl.reset_stack_if_active(&cell_stack);

                let Some(row_object) = item
                    .item()
                    .and_then(|obj| obj.downcast::<glib::BoxedAnyObject>().ok())
                else {
                    return;
                };
                let row = row_object.borrow::<Vec<CellValue>>();
                let Some(value) = row.get(column_index) else {
                    return;
                };

                label.remove_css_class("cell-null");
                label.remove_css_class("cell-numeric");
                label.remove_css_class("cell-blob");
                label.set_xalign(0.0);
                label.set_tooltip_text(None);

                match value {
                    CellValue::Null => label.add_css_class("cell-null"),
                    CellValue::Integer(_) | CellValue::Float(_) => {
                        label.add_css_class("cell-numeric");
                        label.set_xalign(1.0);
                    }
                    CellValue::Bytes(_) => label.add_css_class("cell-blob"),
                    CellValue::Text(_) => {}
                }

                let text = value.display_text();
                if text.len() > 48 || text.contains('\n') {
                    label.set_tooltip_text(Some(&text));
                }
                label.set_text(&text);
            });
        }

        {
            let edit_ctrl = edit_controller.clone();
            factory.connect_unbind(move |_, item| {
                let Some(cell_stack) = item
                    .downcast_ref::<ListItem>()
                    .and_then(|li| li.child())
                    .and_then(|c| c.downcast::<GtkBox>().ok())
                    .and_then(|b| b.first_child())
                    .and_then(|s| s.downcast::<Stack>().ok())
                else {
                    return;
                };
                edit_ctrl.reset_stack_if_active(&cell_stack);
            });
        }

        let column = ColumnViewColumn::new(Some(column_name), Some(factory));
        column.set_resizable(true);
        if on_sort.is_some() {
            let dummy_sorter = CustomSorter::new(|_, _| Ordering::Equal);
            column.set_sorter(Some(&dummy_sorter));
        }
        view.append_column(&column);
        column_widgets.push((column_name.clone(), column));
    }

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
            let Some((col_name, _)) = column_widgets
                .iter()
                .find(|(_, col)| col == &primary_col)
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
