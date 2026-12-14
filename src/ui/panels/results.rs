use crate::db::history::{HistoryEntry, SavedQuery};
use crate::db::query::{CellValue, QueryResult, RowLocator, SortDirection, TablePage};
use crate::services::sql::explain::ExplainPlanAnalysis;
use crate::ui::components::icon;
use crate::ui::components::results::{self, GridEditConfig, ResultsGridHandle, explain_view};
use crate::ui::components::results_history::ResultsHistoryTabs;
use crate::ui::dialogs::export_dialog::ExportFormat;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, Entry, Label, Orientation, ScrolledWindow, SearchEntry,
    Separator, Stack, StackSwitcher, TextBuffer, TextView, WrapMode,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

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
    last_result: Rc<RefCell<Option<(Option<String>, QueryResult)>>>,
    browse_bar: GtkBox,
    browse_separator: Separator,
    insert_row_button: Button,
    delete_row_button: Button,
    search_entry: SearchEntry,
    filter_entry: Entry,
    suppress_search_signal: Rc<Cell<bool>>,
    history_tabs: ResultsHistoryTabs,
    on_sort: Rc<RefCell<Option<Rc<dyn Fn(&str, SortDirection)>>>>,
    on_search: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>,
    on_filter: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>,
    on_reset_browse: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    active_grid: Rc<RefCell<Option<ResultsGridHandle>>>,
    on_edit_cell: Rc<RefCell<Option<Rc<dyn Fn(u32, RowLocator, String, CellValue)>>>>,
    on_insert_row: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    on_delete_row: Rc<RefCell<Option<Rc<dyn Fn(u32, RowLocator)>>>>,
    on_export: Rc<RefCell<Option<Rc<dyn Fn(ExportFormat)>>>>,
    on_edit_notice: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>,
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

    fn set_table_result(
        &self,
        result: &QueryResult,
        table_name: Option<&str>,
        active_sort: Option<(&str, SortDirection)>,
        enable_sort: bool,
        edit_config: GridEditConfig,
    ) {
        while let Some(child) = self.data_container.first_child() {
            self.data_container.remove(&child);
        }

        let sort_cb = if enable_sort {
            let on_sort_ref = self.on_sort.clone();
            Some(Rc::new(move |col: &str, dir: SortDirection| {
                if let Some(callback) = on_sort_ref.borrow().as_ref() {
                    callback(col, dir);
                }
            }) as Rc<dyn Fn(&str, SortDirection)>)
        } else {
            None
        };

        let grid = results::build(result, table_name, active_sort, sort_cb, edit_config);
        self.data_container.append(grid.widget());
        *self.active_grid.borrow_mut() = table_name.map(|_| grid);
        *self.last_result.borrow_mut() = Some((table_name.map(str::to_string), result.clone()));
        self.export_box.set_visible(true);
    }

    pub fn show_query_result(&self, result: &QueryResult, message: &str) {
        self.pagination_box.set_visible(false);
        self.browse_bar.set_visible(false);
        self.browse_separator.set_visible(false);
        self.set_table_result(result, None, None, false, GridEditConfig::default());
        self.messages_buffer.set_text(message);
        self.stack.set_visible_child_name("data");
        self.root.set_visible(true);
    }

    pub fn show_table_page(
        &self,
        table_name: &str,
        page: &TablePage,
        offset: usize,
        page_size: usize,
        active_sort: Option<(&str, SortDirection)>,
    ) {
        self.browse_bar.set_visible(true);
        self.browse_separator.set_visible(true);

        let on_edit = if page.editable {
            let on_edit_ref = self.on_edit_cell.clone();
            Some(Rc::new(
                move |row_idx: u32, locator: RowLocator, col: String, val: CellValue| {
                    if let Some(callback) = on_edit_ref.borrow().as_ref() {
                        callback(row_idx, locator, col, val);
                    }
                },
            )
                as Rc<dyn Fn(u32, RowLocator, String, CellValue)>)
        } else {
            None
        };

        let on_delete = if page.editable {
            let on_delete_ref = self.on_delete_row.clone();
            Some(Rc::new(move |row_idx: u32, locator: RowLocator| {
                if let Some(callback) = on_delete_ref.borrow().as_ref() {
                    callback(row_idx, locator);
                }
            }) as Rc<dyn Fn(u32, RowLocator)>)
        } else {
            None
        };

        self.insert_row_button.set_sensitive(page.editable);
        self.delete_row_button.set_sensitive(page.editable);

        let on_edit_error = {
            let on_notice_ref = self.on_edit_notice.clone();
            Some(Rc::new(move |msg: &str| {
                if let Some(callback) = on_notice_ref.borrow().as_ref() {
                    callback(msg);
                }
            }) as Rc<dyn Fn(&str)>)
        };

        let edit_config = GridEditConfig {
            columns_meta: page.columns.clone(),
            row_locators: page.row_locators.clone(),
            editable: page.editable,
            read_only_reason: page.read_only_reason.clone(),
            on_edit,
            on_delete,
            on_edit_error,
        };

        self.set_table_result(
            &page.result,
            Some(table_name),
            active_sort,
            true,
            edit_config,
        );

        let returned = page.result.rows.len();
        let total_rows = page.total_rows;
        let label_text = if total_rows == 0 || returned == 0 {
            format!("{table_name} · 0 rows")
        } else {
            let start = offset + 1;
            let end = offset + returned;
            format!("{table_name} · {start}–{end} of {total_rows}")
        };

        self.page_label.set_text(&label_text);
        self.prev_button.set_sensitive(offset > 0);
        self.next_button
            .set_sensitive(offset + page_size < total_rows && returned > 0);
        self.pagination_box.set_visible(true);

        let message = match &page.read_only_reason {
            Some(reason) => {
                format!("Browsing \"{table_name}\": {total_rows} total row(s). {reason}")
            }
            None => format!("Browsing \"{table_name}\": {total_rows} total row(s)."),
        };
        self.messages_buffer.set_text(&message);
        self.stack.set_visible_child_name("data");
        self.root.set_visible(true);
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

fn export_format_button(text: &str, tooltip: &str) -> Button {
    let content = GtkBox::new(Orientation::Horizontal, 4);
    content.append(&icon::sized_image("download", 12));
    let label = Label::new(Some(text));
    label.add_css_class("caption");
    content.append(&label);

    let button = Button::new();
    button.set_child(Some(&content));
    button.set_tooltip_text(Some(tooltip));
    button.add_css_class("flat");
    button
}

pub fn build() -> ResultsPanel {
    let root = GtkBox::new(Orientation::Vertical, 0);

    // Create the tab selector.
    let stack = Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    let switcher = StackSwitcher::new();
    switcher.set_stack(Some(&stack));

    // Data view: optional table browse toolbar + results grid.
    let data_page = GtkBox::new(Orientation::Vertical, 0);
    data_page.set_hexpand(true);
    data_page.set_vexpand(true);

    let browse_bar = GtkBox::new(Orientation::Horizontal, 6);
    browse_bar.add_css_class("results-subbar");
    browse_bar.set_visible(false);

    let search_entry = SearchEntry::new();
    search_entry.set_placeholder_text(Some("Search rows…"));
    search_entry.set_width_request(190);

    let filter_entry = Entry::new();
    filter_entry.set_placeholder_text(Some("WHERE filter (e.g. id > 10)"));
    filter_entry.set_hexpand(true);

    let apply_filter_button = Button::with_label("Apply");
    apply_filter_button.add_css_class("flat");

    let reset_browse_button = Button::with_label("Reset");
    reset_browse_button.add_css_class("flat");
    reset_browse_button.set_tooltip_text(Some("Clear search, filter, and sort"));

    let insert_row_button = Button::new();
    insert_row_button.set_child(Some(&icon::sized_image("plus", 14)));
    insert_row_button.add_css_class("flat");
    insert_row_button.set_tooltip_text(Some("Insert new row"));

    let delete_row_button = Button::new();
    delete_row_button.set_child(Some(&icon::sized_image("trash", 14)));
    delete_row_button.add_css_class("flat");
    delete_row_button.set_tooltip_text(Some("Delete selected row (Delete)"));

    browse_bar.append(&search_entry);
    browse_bar.append(&filter_entry);
    browse_bar.append(&apply_filter_button);
    browse_bar.append(&reset_browse_button);
    browse_bar.append(&Separator::new(Orientation::Vertical));
    browse_bar.append(&insert_row_button);
    browse_bar.append(&delete_row_button);

    let browse_separator = Separator::new(Orientation::Horizontal);
    browse_separator.set_visible(false);

    let data_container = GtkBox::new(Orientation::Vertical, 0);
    data_container.set_hexpand(true);
    data_container.set_vexpand(true);

    data_page.append(&browse_bar);
    data_page.append(&browse_separator);
    data_page.append(&data_container);

    stack.add_titled(&data_page, Some("data"), "Data");

    // Messages view.
    let messages_view = TextView::new();
    messages_view.set_editable(false);
    messages_view.set_cursor_visible(false);
    messages_view.set_monospace(true);
    messages_view.set_wrap_mode(WrapMode::WordChar);
    messages_view.set_left_margin(12);
    messages_view.set_right_margin(12);
    messages_view.set_top_margin(8);
    messages_view.set_bottom_margin(8);

    let messages_buffer = messages_view.buffer();

    let messages_scroll = ScrolledWindow::new();
    messages_scroll.set_hexpand(true);
    messages_scroll.set_vexpand(true);
    messages_scroll.set_child(Some(&messages_view));

    stack.add_titled(&messages_scroll, Some("messages"), "Messages");

    let plan_container = GtkBox::new(Orientation::Vertical, 0);
    plan_container.set_hexpand(true);
    plan_container.set_vexpand(true);
    plan_container.append(&explain_view::build_placeholder());
    stack.add_titled(&plan_container, Some("plan"), "Plan");

    let history_tabs = ResultsHistoryTabs::build();
    stack.add_titled(&history_tabs.history_page, Some("history"), "History");
    stack.add_titled(&history_tabs.saved_page, Some("saved"), "Saved");

    // Show Data by default.
    stack.set_visible_child_name("data");

    // Pagination controls (visible when browsing a table/view).
    let pagination_box = GtkBox::new(Orientation::Horizontal, 4);
    pagination_box.set_halign(Align::End);
    pagination_box.set_valign(Align::Center);
    pagination_box.set_visible(false);

    let page_label = Label::new(None);
    page_label.add_css_class("dim-label");
    page_label.add_css_class("caption");
    page_label.set_margin_end(6);

    let prev_button = Button::new();
    prev_button.set_child(Some(&icon::image("chevron-left")));
    prev_button.set_tooltip_text(Some("Previous page"));
    prev_button.add_css_class("flat");

    let next_button = Button::new();
    next_button.set_child(Some(&icon::image("chevron-right")));
    next_button.set_tooltip_text(Some("Next page"));
    next_button.add_css_class("flat");

    pagination_box.append(&page_label);
    pagination_box.append(&prev_button);
    pagination_box.append(&next_button);

    let export_csv_btn = export_format_button("CSV", "Export results as CSV");
    let export_json_btn = export_format_button("JSON", "Export results as JSON");

    let export_box = GtkBox::new(Orientation::Horizontal, 2);
    export_box.set_valign(Align::Center);
    export_box.append(&export_csv_btn);
    export_box.append(&export_json_btn);
    export_box.set_visible(false);

    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    // Assemble the panel.
    let header = GtkBox::new(Orientation::Horizontal, 6);
    header.add_css_class("results-toolbar");
    header.append(&switcher);
    header.append(&spacer);
    header.append(&pagination_box);
    header.append(&export_box);

    let separator = Separator::new(Orientation::Horizontal);

    root.append(&header);
    root.append(&separator);
    root.append(&stack);

    let suppress_search_signal = Rc::new(Cell::new(false));
    let last_result: Rc<RefCell<Option<(Option<String>, QueryResult)>>> =
        Rc::new(RefCell::new(None));
    let on_sort: Rc<RefCell<Option<Rc<dyn Fn(&str, SortDirection)>>>> = Rc::new(RefCell::new(None));
    let on_search: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>> = Rc::new(RefCell::new(None));
    let on_filter: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>> = Rc::new(RefCell::new(None));
    let on_reset_browse: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let active_grid: Rc<RefCell<Option<ResultsGridHandle>>> = Rc::new(RefCell::new(None));
    let on_edit_cell: Rc<RefCell<Option<Rc<dyn Fn(u32, RowLocator, String, CellValue)>>>> =
        Rc::new(RefCell::new(None));
    let on_insert_row: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let on_delete_row: Rc<RefCell<Option<Rc<dyn Fn(u32, RowLocator)>>>> =
        Rc::new(RefCell::new(None));
    let on_export: Rc<RefCell<Option<Rc<dyn Fn(ExportFormat)>>>> = Rc::new(RefCell::new(None));
    let on_edit_notice: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>> = Rc::new(RefCell::new(None));

    for (btn, fmt) in [
        (&export_csv_btn, ExportFormat::Csv),
        (&export_json_btn, ExportFormat::Json),
    ] {
        let on_export = on_export.clone();
        btn.connect_clicked(move |_| {
            if let Some(callback) = on_export.borrow().as_ref() {
                callback(fmt);
            }
        });
    }

    {
        let on_search = on_search.clone();
        let suppress = suppress_search_signal.clone();
        search_entry.connect_search_changed(move |entry| {
            if suppress.get() {
                return;
            }
            if let Some(callback) = on_search.borrow().as_ref() {
                callback(entry.text().as_str());
            }
        });
    }

    {
        let on_filter = on_filter.clone();
        filter_entry.connect_activate(move |entry| {
            if let Some(callback) = on_filter.borrow().as_ref() {
                callback(entry.text().as_str());
            }
        });
    }

    {
        let on_filter = on_filter.clone();
        let filter_entry_for_btn = filter_entry.clone();
        apply_filter_button.connect_clicked(move |_| {
            if let Some(callback) = on_filter.borrow().as_ref() {
                callback(filter_entry_for_btn.text().as_str());
            }
        });
    }

    {
        let on_reset_browse = on_reset_browse.clone();
        reset_browse_button.connect_clicked(move |_| {
            if let Some(callback) = on_reset_browse.borrow().as_ref() {
                callback();
            }
        });
    }

    {
        let on_insert_row = on_insert_row.clone();
        insert_row_button.connect_clicked(move |_| {
            if let Some(callback) = on_insert_row.borrow().as_ref() {
                callback();
            }
        });
    }

    {
        let active_grid_for_del = active_grid.clone();
        delete_row_button.connect_clicked(move |_| {
            if let Some(grid) = active_grid_for_del.borrow().as_ref() {
                grid.delete_selected_row();
            }
        });
    }

    {
        let pagination_box_for_switch = pagination_box.clone();
        let export_for_switch = export_box.clone();
        let last_result_for_switch = last_result.clone();
        stack.connect_visible_child_name_notify(move |stack| {
            let on_data = stack.visible_child_name().as_deref() == Some("data");
            if !on_data {
                pagination_box_for_switch.set_visible(false);
            }
            export_for_switch.set_visible(on_data && last_result_for_switch.borrow().is_some());
        });
    }

    ResultsPanel {
        root,
        data_container,
        messages_buffer,
        plan_container,
        stack,
        pagination_box,
        page_label,
        prev_button,
        next_button,
        export_box,
        last_result,
        browse_bar,
        browse_separator,
        insert_row_button,
        delete_row_button,
        search_entry,
        filter_entry,
        suppress_search_signal,
        history_tabs,
        on_sort,
        on_search,
        on_filter,
        on_reset_browse,
        active_grid,
        on_edit_cell,
        on_insert_row,
        on_delete_row,
        on_export,
        on_edit_notice,
    }
}
