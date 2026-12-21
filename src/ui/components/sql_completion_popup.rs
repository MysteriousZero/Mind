use crate::db::schema::SchemaSnapshot;
use crate::services::sql::completion::{self, CompletionItem, CompletionKind};
use crate::services::sql::dialect::SqlDialect;
use crate::services::sql::lexer::is_ident_char;
use crate::ui::components::icon;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, EventControllerFocus, EventControllerKey, GestureClick, Image, Label, ListItem,
    ListScrollFlags, ListView, Orientation, PolicyType, Popover, PositionType, PropagationPhase,
    ScrolledWindow, SignalListItemFactory, SingleSelection, TextWindowType,
};
use sourceview5::prelude::BufferExt;
use sourceview5::{Buffer, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub struct CompletionPopupHandle {
    hide_fn: Rc<dyn Fn()>,
}

impl CompletionPopupHandle {
    pub fn hide(&self) {
        (self.hide_fn)();
    }
}

fn completion_icon_name(item: &CompletionItem) -> &'static str {
    match item.kind {
        CompletionKind::Table => "table",
        CompletionKind::View => "eye",
        CompletionKind::Column if item.is_primary_key => "key-round",
        CompletionKind::Column => "columns-3",
        CompletionKind::Function => "zap",
        CompletionKind::Type => "list-tree",
        CompletionKind::Keyword => "file-text",
    }
}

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

    let refresh_popup: Rc<dyn Fn(bool)> = {
        let view = view.clone();
        let buffer = buffer.clone();
        let schema = schema.clone();
        let dialect = dialect.clone();
        let store = store.clone();
        let selection = selection.clone();
        let list_view = list_view.clone();
        let popover = popover.clone();
        let active_prefix_chars = active_prefix_chars.clone();

        Rc::new(move |force_show: bool| {
            let start = buffer.start_iter();
            let end = buffer.end_iter();
            let cursor_iter = buffer.iter_at_offset(buffer.cursor_position());
            let full_sql = buffer.text(&start, &end, false);
            let before_cursor = buffer.text(&start, &cursor_iter, false);
            let cursor_byte_offset = before_cursor.len();

            let ends_with_dot = before_cursor.ends_with('.');
            let at_word_end = cursor_iter.is_end()
                || !cursor_iter.char().is_alphanumeric() && !is_ident_char(cursor_iter.char());

            let is_mql = buffer.language().is_some_and(|l| l.id() != "sql");
            let query = if is_mql {
                use crate::services::mql::{BuiltinMqlLanguageProvider, MqlLanguageProvider};
                let prefix_start = before_cursor
                    .char_indices()
                    .rfind(|&(_, c)| !c.is_alphanumeric() && c != '_')
                    .map_or(0, |(i, c)| i + c.len_utf8());
                let prefix = before_cursor[prefix_start..].to_string();
                let items = BuiltinMqlLanguageProvider
                    .complete(&prefix, schema.borrow().as_ref())
                    .into_iter()
                    .map(|m| CompletionItem {
                        label: m.label,
                        insert_text: m.insert_text,
                        detail: m.detail,
                        kind: CompletionKind::Function,
                        cursor_back: 0,
                        is_primary_key: false,
                        score: 100,
                    })
                    .collect();
                completion::CompletionQuery { prefix, items }
            } else {
                completion::suggest_completions(
                    dialect.get(),
                    &full_sql,
                    cursor_byte_offset,
                    schema.borrow().as_ref(),
                )
            };

            if !force_show && !popover.is_visible() {
                let should_auto_open = at_word_end
                    && !query.items.is_empty()
                    && (!query.prefix.is_empty() || ends_with_dot);
                if !should_auto_open {
                    return;
                }
            }

            if query.items.is_empty() {
                popover.popdown();
                return;
            }

            active_prefix_chars.set(query.prefix.chars().count());
            let objs: Vec<glib::BoxedAnyObject> = query
                .items
                .into_iter()
                .map(glib::BoxedAnyObject::new)
                .collect();
            store.splice(0, store.n_items(), &objs);
            selection.set_selected(0);
            list_view.scroll_to(0, ListScrollFlags::NONE, None);

            let loc = view.iter_location(&cursor_iter);
            let (wx, wy) = view.buffer_to_window_coords(TextWindowType::Widget, loc.x(), loc.y());
            popover.set_pointing_to(Some(&gdk::Rectangle::new(wx, wy, 1, loc.height().max(16))));

            if !popover.is_visible() {
                popover.popup();
            }
        })
    };

    let accept_selected: Rc<dyn Fn()> = {
        let view = view.clone();
        let buffer = buffer.clone();
        let selection = selection.clone();
        let popover = popover.clone();
        let active_prefix_chars = active_prefix_chars.clone();
        let suppress_change = suppress_change.clone();

        Rc::new(move || {
            if !popover.is_visible() {
                return;
            }
            let Some(boxed) = selection
                .selected_item()
                .and_then(|obj| obj.downcast::<glib::BoxedAnyObject>().ok())
            else {
                popover.popdown();
                return;
            };
            let item = boxed.borrow::<CompletionItem>().clone();

            suppress_change.set(true);
            let mut end = buffer.iter_at_offset(buffer.cursor_position());
            let mut start = end;
            let back = active_prefix_chars.get();
            if back > 0 {
                start.backward_chars(back as i32);
            }

            buffer.begin_user_action();
            buffer.delete(&mut start, &mut end);
            buffer.insert(&mut start, &item.insert_text);
            if item.cursor_back > 0 {
                start.backward_chars(item.cursor_back as i32);
                buffer.place_cursor(&start);
            }
            buffer.end_user_action();
            suppress_change.set(false);

            popover.popdown();
            view.grab_focus();
        })
    };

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
