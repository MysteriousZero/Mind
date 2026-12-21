use super::context_actions::get_row_values;
use super::edit_parser::notify_edit_error;
use super::inline_editor::{EditErrorCallback, InlineEditController};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, QueryResult, RowLocator};
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, ColumnView, ColumnViewColumn, CustomSorter, Entry, GestureClick, Label,
    ListItem, Ordering, Orientation, PopoverMenu, SignalListItemFactory, SingleSelection, Stack,
    gdk, glib, graphene,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(super) struct GridColumnsCtx {
    pub view: ColumnView,
    pub container: GtkBox,
    pub selection: SingleSelection,
    pub popover: PopoverMenu,
    pub active_column: Rc<Cell<usize>>,
    pub active_row: Rc<Cell<Option<u32>>>,
    pub row_locators: Rc<RefCell<Vec<Option<RowLocator>>>>,
    pub editable: bool,
    pub has_edit_handler: bool,
    pub has_sort: bool,
    pub read_only_reason: Rc<Option<String>>,
    pub on_edit_error: EditErrorCallback,
    pub edit_controller: InlineEditController,
    pub columns_meta: Vec<ColumnMetadata>,
}

pub(super) fn build_grid_columns(
    result: &QueryResult,
    ctx: GridColumnsCtx,
) -> Vec<(String, ColumnViewColumn)> {
    let view = ctx.view;
    let container = ctx.container;
    let selection = ctx.selection;
    let popover = ctx.popover;
    let active_column = ctx.active_column;
    let active_row = ctx.active_row;
    let row_locators = ctx.row_locators;
    let editable = ctx.editable;
    let has_edit_handler = ctx.has_edit_handler;
    let read_only_reason = ctx.read_only_reason;
    let on_edit_error = ctx.on_edit_error;
    let edit_controller = ctx.edit_controller;
    let columns_meta = ctx.columns_meta;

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
        if ctx.has_sort {
            let dummy_sorter = CustomSorter::new(|_, _| Ordering::Equal);
            column.set_sorter(Some(&dummy_sorter));
        }
        view.append_column(&column);
        column_widgets.push((column_name.clone(), column));
    }
    column_widgets
}
