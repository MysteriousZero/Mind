pub use super::sql_completion_popup_logic::CompletionPopupHandle;
use super::sql_completion_popup_logic::{
    CompletionLogicCtx, build_completion_handlers, completion_icon_name,
};
use crate::db::schema::SchemaSnapshot;
use crate::services::sql::completion::CompletionItem;
use crate::services::sql::dialect::SqlDialect;
use crate::ui::components::icon;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, EventControllerFocus, EventControllerKey, GestureClick, Image, Label, ListItem,
    ListScrollFlags, ListView, Orientation, PolicyType, Popover, PositionType, PropagationPhase,
    ScrolledWindow, SignalListItemFactory, SingleSelection,
};
use sourceview5::{Buffer, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub fn attach(
    view: &View,
    buffer: &Buffer,
    schema: &Rc<RefCell<Option<SchemaSnapshot>>>,
    dialect: &Rc<Cell<SqlDialect>>,
) -> CompletionPopupHandle {
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let selection = SingleSelection::new(Some(store.clone()));
    selection.set_autoselect(true);
    selection.set_can_unselect(false);

    let factory = SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(list_item) = item.downcast_ref::<ListItem>() else {
            return;
        };
        let row = GtkBox::new(Orientation::Horizontal, 8);
        row.set_margin_start(8);
        row.set_margin_end(8);
        row.set_margin_top(4);
        row.set_margin_bottom(4);

        let img = Image::new();
        img.set_pixel_size(14);
        img.add_css_class("dim-label");

        let label = Label::new(None);
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.add_css_class("monospace");

        let detail = Label::new(None);
        detail.set_xalign(1.0);
        detail.add_css_class("dim-label");
        detail.add_css_class("caption");

        row.append(&img);
        row.append(&label);
        row.append(&detail);
        list_item.set_child(Some(&row));
    });

    factory.connect_bind(|_, item| {
        let Some(list_item) = item.downcast_ref::<ListItem>() else {
            return;
        };
        let Some(boxed) = list_item
            .item()
            .and_then(|obj| obj.downcast::<glib::BoxedAnyObject>().ok())
        else {
            return;
        };
        let completion = boxed.borrow::<CompletionItem>();
        let Some(row) = list_item.child().and_downcast::<GtkBox>() else {
            return;
        };
        let Some(img) = row.first_child().and_downcast::<Image>() else {
            return;
        };
        let Some(label) = img.next_sibling().and_downcast::<Label>() else {
            return;
        };
        let Some(detail) = label.next_sibling().and_downcast::<Label>() else {
            return;
        };

        let paintable =
            icon::from_resource(&icon::resource_path(completion_icon_name(&completion)));
        img.set_paintable(Some(&paintable));
        label.set_text(&completion.label);
        detail.set_text(&completion.detail);
    });

    let list_view = ListView::new(Some(selection.clone()), Some(factory));
    list_view.add_css_class("sql-completion-list");
    list_view.set_single_click_activate(true);
    list_view.set_can_focus(false);

    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .min_content_width(300)
        .max_content_height(240)
        .propagate_natural_height(true)
        .child(&list_view)
        .build();
    scroll.set_can_focus(false);

    let popover = Popover::new();
    popover.add_css_class("sql-completion-popover");
    popover.set_has_arrow(false);
    popover.set_autohide(false);
    popover.set_can_focus(false);
    popover.set_position(PositionType::Bottom);
    popover.set_child(Some(&scroll));
    popover.set_parent(view);

    {
        let popover_destroy = popover.clone();
        view.connect_destroy(move |_| {
            popover_destroy.unparent();
        });
    }

    let active_prefix_chars = Rc::new(Cell::new(0usize));
    let suppress_change = Rc::new(Cell::new(false));

    let (refresh_popup, accept_selected) = build_completion_handlers(CompletionLogicCtx {
        view: view.clone(),
        buffer: buffer.clone(),
        schema: schema.clone(),
        dialect: dialect.clone(),
        store: store.clone(),
        selection: selection.clone(),
        list_view: list_view.clone(),
        popover: popover.clone(),
        active_prefix_chars,
        suppress_change: suppress_change.clone(),
    });

    // Refresh completion suggestions as the user types or backspaces.
    {
        let view = view.clone();
        let popover = popover.clone();
        let suppress_change = suppress_change.clone();
        let refresh_popup = refresh_popup.clone();

        buffer.connect_changed(move |_| {
            if suppress_change.get() {
                return;
            }
            if !view.has_focus() {
                popover.popdown();
                return;
            }
            refresh_popup(false);
        });
    }

    // Accept item when clicked in the list.
    {
        let accept_selected = accept_selected.clone();
        list_view.connect_activate(move |_, _| {
            accept_selected();
        });
    }

    // Intercept Ctrl+Space and popup navigation keys before TextView/IM handles them.
    {
        let key_ctrl = EventControllerKey::new();
        key_ctrl.set_propagation_phase(PropagationPhase::Capture);

        let popover = popover.clone();
        let selection = selection.clone();
        let store = store.clone();
        let list_view = list_view.clone();
        let refresh_popup = refresh_popup.clone();
        let accept_selected = accept_selected.clone();

        key_ctrl.connect_key_pressed(move |_, key, _, modifiers| {
            let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            let alt = modifiers.contains(gdk::ModifierType::ALT_MASK);

            if (ctrl && !alt && key == gdk::Key::space) || (alt && !ctrl && key == gdk::Key::slash)
            {
                refresh_popup(true);
                return glib::Propagation::Stop;
            }

            if !popover.is_visible() {
                return glib::Propagation::Proceed;
            }

            let count = store.n_items();
            let current = selection.selected();

            match key {
                gdk::Key::Down | gdk::Key::KP_Down => {
                    if count > 0 {
                        let next = if current == gtk::INVALID_LIST_POSITION {
                            0
                        } else {
                            (current + 1).min(count - 1)
                        };
                        selection.set_selected(next);
                        list_view.scroll_to(next, ListScrollFlags::NONE, None);
                    }
                    glib::Propagation::Stop
                }
                gdk::Key::Up | gdk::Key::KP_Up => {
                    if count > 0 {
                        let prev = if current == gtk::INVALID_LIST_POSITION {
                            0
                        } else {
                            current.saturating_sub(1)
                        };
                        selection.set_selected(prev);
                        list_view.scroll_to(prev, ListScrollFlags::NONE, None);
                    }
                    glib::Propagation::Stop
                }
                gdk::Key::Page_Down => {
                    if count > 0 {
                        let next = (current.saturating_add(6)).min(count - 1);
                        selection.set_selected(next);
                        list_view.scroll_to(next, ListScrollFlags::NONE, None);
                    }
                    glib::Propagation::Stop
                }
                gdk::Key::Page_Up => {
                    if count > 0 {
                        let prev = current.saturating_sub(6);
                        selection.set_selected(prev);
                        list_view.scroll_to(prev, ListScrollFlags::NONE, None);
                    }
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab => {
                    accept_selected();
                    glib::Propagation::Stop
                }
                gdk::Key::Escape => {
                    popover.popdown();
                    glib::Propagation::Stop
                }
                gdk::Key::Left | gdk::Key::Right | gdk::Key::Home | gdk::Key::End => {
                    popover.popdown();
                    glib::Propagation::Proceed
                }
                _ => glib::Propagation::Proceed,
            }
        });
        view.add_controller(key_ctrl);
    }

    // Dismiss popup when clicking inside the editor or leaving editor focus.
    {
        let click_ctrl = GestureClick::builder().button(0).build();
        let popover = popover.clone();
        click_ctrl.connect_pressed(move |_, _, _, _| {
            popover.popdown();
        });
        view.add_controller(click_ctrl);
    }
    {
        let focus_ctrl = EventControllerFocus::new();
        let popover = popover.clone();
        let view_for_focus = view.clone();
        focus_ctrl.connect_leave(move |_| {
            let popover = popover.clone();
            let view_for_focus = view_for_focus.clone();
            glib::idle_add_local_once(move || {
                if !view_for_focus.has_focus() {
                    popover.popdown();
                }
            });
        });
        view.add_controller(focus_ctrl);
    }

    let hide_fn: Rc<dyn Fn()> = Rc::new(move || {
        popover.popdown();
    });

    CompletionPopupHandle { hide_fn }
}
