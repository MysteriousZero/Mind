mod browse;
mod build;

pub use build::build;

use crate::db::history::{HistoryEntry, SavedQuery};
use crate::db::query::{CellValue, QueryResult, RowLocator, SortDirection};
use crate::services::sql::explain::ExplainPlanAnalysis;
use crate::ui::components::results::{ResultsGridHandle, explain_view};
use crate::ui::components::results_history::ResultsHistoryTabs;
use crate::ui::dialogs::export_dialog::ExportFormat;
use gtk::prelude::*;
use gtk::{Box as GtkBox, Button, Entry, Label, SearchEntry, Separator, Stack, TextBuffer};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(super) type LastResultCell = Rc<RefCell<Option<(Option<String>, QueryResult)>>>;
pub(super) type SortCallback = Rc<RefCell<Option<Rc<dyn Fn(&str, SortDirection)>>>>;
pub(super) type StrCallback = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;
pub(super) type VoidCallback = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
pub(super) type EditCellCallback =
    Rc<RefCell<Option<Rc<dyn Fn(u32, RowLocator, String, CellValue)>>>>;
pub(super) type DeleteRowCallback = Rc<RefCell<Option<Rc<dyn Fn(u32, RowLocator)>>>>;
pub(super) type ExportCallback = Rc<RefCell<Option<Rc<dyn Fn(ExportFormat)>>>>;

#[derive(Clone)]
pub struct ResultsPanel {
    pub root: GtkBox,
    pub data_container: GtkBox,
    pub messages_buffer: TextBuffer,
    plan_container: GtkBox,
    pub stack: Stack,
    pub pagination_box: GtkBox,
    pub page_label: Label,
    pub prev_button: Button,
    pub next_button: Button,
    export_box: GtkBox,
    last_result: LastResultCell,
    browse_bar: GtkBox,
    browse_separator: Separator,
    insert_row_button: Button,
    delete_row_button: Button,
    search_entry: SearchEntry,
    filter_entry: Entry,
    suppress_search_signal: Rc<Cell<bool>>,
    history_tabs: ResultsHistoryTabs,
    on_sort: SortCallback,
    on_search: StrCallback,
    on_filter: StrCallback,
    on_reset_browse: VoidCallback,
    active_grid: Rc<RefCell<Option<ResultsGridHandle>>>,
    on_edit_cell: EditCellCallback,
    on_insert_row: VoidCallback,
    on_delete_row: DeleteRowCallback,
    on_export: ExportCallback,
    on_edit_notice: StrCallback,
}

impl ResultsPanel {
    pub fn set_on_open_sql(&self, handler: impl Fn(Option<&str>, &str) + 'static) {
        *self.history_tabs.on_open_sql.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_clear_history(&self, handler: impl Fn() + 'static) {
        *self.history_tabs.on_clear_history.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_delete_saved(&self, handler: impl Fn(i64) + 'static) {
        *self.history_tabs.on_delete_saved.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_sort(&self, handler: impl Fn(&str, SortDirection) + 'static) {
        *self.on_sort.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_search(&self, handler: impl Fn(&str) + 'static) {
        *self.on_search.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_filter(&self, handler: impl Fn(&str) + 'static) {
        *self.on_filter.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_reset_browse(&self, handler: impl Fn() + 'static) {
        *self.on_reset_browse.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_edit_cell(&self, handler: impl Fn(u32, RowLocator, String, CellValue) + 'static) {
        *self.on_edit_cell.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_insert_row(&self, handler: impl Fn() + 'static) {
        *self.on_insert_row.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_delete_row(&self, handler: impl Fn(u32, RowLocator) + 'static) {
        *self.on_delete_row.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_export(&self, handler: impl Fn(ExportFormat) + 'static) {
        *self.on_export.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_edit_notice(&self, handler: impl Fn(&str) + 'static) {
        *self.on_edit_notice.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn active_export_data(&self) -> Option<(Option<String>, QueryResult)> {
        self.last_result.borrow().clone()
    }

    pub fn update_browsed_row(
        &self,
        row_index: u32,
        values: Vec<CellValue>,
        locator: Option<RowLocator>,
    ) {
        if let Some((_, result)) = self.last_result.borrow_mut().as_mut()
            && let Some(slot) = result.rows.get_mut(row_index as usize)
        {
            *slot = values.clone();
        }
        if let Some(grid) = self.active_grid.borrow().as_ref() {
            grid.update_row(row_index, values, locator);
        }
    }

    pub fn reset_browse_inputs(&self) {
        self.suppress_search_signal.set(true);
        self.search_entry.set_text("");
        self.suppress_search_signal.set(false);
        self.filter_entry.set_text("");
    }

    pub fn show_message(&self, message: &str) {
        self.pagination_box.set_visible(false);
        self.messages_buffer.set_text(message);
        self.stack.set_visible_child_name("messages");
        self.root.set_visible(true);
    }

    pub fn show_explain_plan(&self, sql: &str, analysis: &ExplainPlanAnalysis, duration_ms: u64) {
        self.pagination_box.set_visible(false);
        while let Some(child) = self.plan_container.first_child() {
            self.plan_container.remove(&child);
        }
        self.plan_container
            .append(&explain_view::build_plan_view(sql, analysis, duration_ms));
        self.stack.set_visible_child_name("plan");
        self.root.set_visible(true);
    }

    pub fn show_history_tab(&self) {
        self.pagination_box.set_visible(false);
        self.stack.set_visible_child_name("history");
        self.root.set_visible(true);
    }

    pub fn show_history_message(&self, message: &str) {
        self.history_tabs.show_history_message(message);
    }

    pub fn show_saved_message(&self, message: &str) {
        self.history_tabs.show_saved_message(message);
    }

    pub fn refresh_history(&self, entries: &[HistoryEntry]) {
        self.history_tabs.refresh_history(entries);
    }

    pub fn refresh_saved(&self, queries: &[SavedQuery]) {
        self.history_tabs.refresh_saved(queries);
    }

    pub fn clear(&self) {
        *self.active_grid.borrow_mut() = None;
        *self.last_result.borrow_mut() = None;
        self.export_box.set_visible(false);
        while let Some(child) = self.data_container.first_child() {
            self.data_container.remove(&child);
        }
        self.messages_buffer.set_text("");
        while let Some(child) = self.plan_container.first_child() {
            self.plan_container.remove(&child);
        }
        self.plan_container
            .append(&explain_view::build_placeholder());
        self.page_label.set_text("");
        self.pagination_box.set_visible(false);
        self.browse_bar.set_visible(false);
        self.browse_separator.set_visible(false);
        self.reset_browse_inputs();
        self.root.set_visible(false);
    }
}
