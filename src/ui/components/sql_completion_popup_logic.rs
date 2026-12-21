use crate::db::schema::SchemaSnapshot;
use crate::services::sql::completion::{self, CompletionItem, CompletionKind};
use crate::services::sql::dialect::SqlDialect;
use crate::services::sql::lexer::is_ident_char;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{ListScrollFlags, ListView, Popover, SingleSelection, TextWindowType};
use sourceview5::prelude::BufferExt;
use sourceview5::{Buffer, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub struct CompletionPopupHandle {
    pub(super) hide_fn: Rc<dyn Fn()>,
}

impl CompletionPopupHandle {
    pub fn hide(&self) {
        (self.hide_fn)();
    }
}

pub(super) fn completion_icon_name(item: &CompletionItem) -> &'static str {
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

pub(super) struct CompletionLogicCtx {
    pub view: View,
    pub buffer: Buffer,
    pub schema: Rc<RefCell<Option<SchemaSnapshot>>>,
    pub dialect: Rc<Cell<SqlDialect>>,
    pub store: gio::ListStore,
    pub selection: SingleSelection,
    pub list_view: ListView,
    pub popover: Popover,
    pub active_prefix_chars: Rc<Cell<usize>>,
    pub suppress_change: Rc<Cell<bool>>,
}

pub(super) type RefreshPopupFn = Rc<dyn Fn(bool)>;
pub(super) type AcceptSelectedFn = Rc<dyn Fn()>;

pub(super) fn build_completion_handlers(
    ctx: CompletionLogicCtx,
) -> (RefreshPopupFn, AcceptSelectedFn) {
    let view = ctx.view;
    let buffer = ctx.buffer;
    let schema = ctx.schema;
    let dialect = ctx.dialect;
    let store = ctx.store;
    let selection = ctx.selection;
    let list_view = ctx.list_view;
    let popover = ctx.popover;
    let active_prefix_chars = ctx.active_prefix_chars;
    let suppress_change = ctx.suppress_change;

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
    (refresh_popup, accept_selected)
}
