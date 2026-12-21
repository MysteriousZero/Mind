use super::edit_parser::{notify_edit_error, parse_edited_cell_value};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator};
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, Button, ColumnView, Entry, EventControllerKey, Orientation, Popover,
    PositionType, ScrolledWindow, Stack, TextView, WrapMode,
};
use std::cell::RefCell;
use std::rc::Rc;

pub type EditCellCallback = Option<Rc<dyn Fn(u32, RowLocator, String, CellValue)>>;
pub type EditErrorCallback = Option<Rc<dyn Fn(&str)>>;

pub(super) struct ActiveInlineEdit {
    pub(super) row_index: u32,
    pub(super) column_name: String,
    pub(super) column_meta: Option<ColumnMetadata>,
    pub(super) locator: RowLocator,
    pub(super) original_value: CellValue,
    pub(super) stack: Stack,
    pub(super) entry: Entry,
}

pub(super) struct ActiveMultilineEdit {
    pub(super) row_index: u32,
    pub(super) column_name: String,
    pub(super) column_meta: Option<ColumnMetadata>,
    pub(super) locator: RowLocator,
    pub(super) original_value: CellValue,
}

#[derive(Clone)]
pub struct InlineEditController {
    pub(super) active_inline: Rc<RefCell<Option<ActiveInlineEdit>>>,
    pub(super) active_multiline: Rc<RefCell<Option<ActiveMultilineEdit>>>,
    pub(super) multiline_popover: Popover,
    pub(super) multiline_view: TextView,
    pub(super) on_edit: EditCellCallback,
    pub(super) on_edit_error: EditErrorCallback,
}

impl InlineEditController {
    pub fn new(
        container: &GtkBox,
        view: &ColumnView,
        on_edit: EditCellCallback,
        on_edit_error: EditErrorCallback,
    ) -> Self {
        let active_inline: Rc<RefCell<Option<ActiveInlineEdit>>> = Rc::new(RefCell::new(None));
        let active_multiline: Rc<RefCell<Option<ActiveMultilineEdit>>> =
            Rc::new(RefCell::new(None));

        let multiline_popover = Popover::new();
        multiline_popover.set_has_arrow(true);
        multiline_popover.set_position(PositionType::Bottom);
        multiline_popover.set_autohide(true);
        multiline_popover.set_parent(container);

        let multiline_box = GtkBox::new(Orientation::Vertical, 6);
        multiline_box.set_margin_start(8);
        multiline_box.set_margin_end(8);
        multiline_box.set_margin_top(8);
        multiline_box.set_margin_bottom(8);
        multiline_box.set_size_request(320, 140);

        let multiline_view = TextView::new();
        multiline_view.add_css_class("cell-multiline-editor");
        multiline_view.set_wrap_mode(WrapMode::WordChar);
        multiline_view.set_accepts_tab(false);

        let multiline_scroll = ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .child(&multiline_view)
            .build();
        multiline_box.append(&multiline_scroll);

        let multiline_actions = GtkBox::new(Orientation::Horizontal, 6);
        multiline_actions.set_halign(gtk::Align::End);
        let cancel_btn = Button::with_label("Cancel");
        let save_btn = Button::with_label("Save");
        save_btn.add_css_class("suggested-action");
        multiline_actions.append(&cancel_btn);
        multiline_actions.append(&save_btn);
        multiline_box.append(&multiline_actions);

        multiline_popover.set_child(Some(&multiline_box));

        let controller = Self {
            active_inline,
            active_multiline,
            multiline_popover,
            multiline_view,
            on_edit,
            on_edit_error,
        };

        let commit_multiline: Rc<dyn Fn()> = {
            let active_multiline = controller.active_multiline.clone();
            let multiline_view = controller.multiline_view.clone();
            let multiline_popover = controller.multiline_popover.clone();
            let on_edit = controller.on_edit.clone();
            let on_edit_error = controller.on_edit_error.clone();
            let view = view.clone();
            Rc::new(move || {
                let Some(pending) = active_multiline.borrow().as_ref().map(|e| {
                    (
                        e.row_index,
                        e.column_name.clone(),
                        e.column_meta.clone(),
                        e.locator.clone(),
                        e.original_value.clone(),
                    )
                }) else {
                    return;
                };
                let (row_index, column_name, column_meta, locator, original_value) = pending;
                let buffer = multiline_view.buffer();
                let start = buffer.start_iter();
                let end = buffer.end_iter();
                let text = buffer.text(&start, &end, false).to_string();

                match parse_edited_cell_value(&text, &original_value, column_meta.as_ref()) {
                    Ok(new_value) => {
                        active_multiline.borrow_mut().take();
                        multiline_popover.popdown();
                        view.grab_focus();
                        if new_value != original_value
                            && let Some(cb) = on_edit.as_ref()
                        {
                            cb(row_index, locator, column_name, new_value);
                        }
                    }
                    Err(msg) => {
                        notify_edit_error(&on_edit_error, &msg);
                        multiline_view.grab_focus();
                    }
                }
            })
        };

        {
            let ctrl = controller.clone();
            let view = view.clone();
            cancel_btn.connect_clicked(move |_| {
                ctrl.cancel_all();
                view.grab_focus();
            });
        }
        {
            let commit_multiline = commit_multiline.clone();
            save_btn.connect_clicked(move |_| {
                commit_multiline();
            });
        }
        {
            let active_multiline = controller.active_multiline.clone();
            controller.multiline_popover.connect_closed(move |_| {
                active_multiline.borrow_mut().take();
            });
        }
        {
            let key_ctrl = EventControllerKey::new();
            let ctrl = controller.clone();
            let view = view.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, modifiers| {
                let is_ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
                if key == gdk::Key::Escape {
                    ctrl.cancel_all();
                    view.grab_focus();
                    return glib::Propagation::Stop;
                }
                if is_ctrl && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                    commit_multiline();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            controller.multiline_view.add_controller(key_ctrl);
        }

        controller
    }

    pub fn unparent(&self) {
        self.multiline_popover.unparent();
    }

    pub fn cancel_all(&self) {
        if let Some(edit) = self.active_inline.borrow_mut().take() {
            edit.stack.set_visible_child_name("view");
        }
        if self.active_multiline.borrow_mut().take().is_some() {
            self.multiline_popover.popdown();
        }
    }

    pub fn is_editing(&self) -> bool {
        self.active_inline.borrow().is_some() || self.active_multiline.borrow().is_some()
    }

    pub fn reset_stack_if_active(&self, stack: &Stack) {
        if self
            .active_inline
            .borrow()
            .as_ref()
            .is_some_and(|edit| &edit.stack == stack)
        {
            self.active_inline.borrow_mut().take();
        }
        stack.set_visible_child_name("view");
    }
}
