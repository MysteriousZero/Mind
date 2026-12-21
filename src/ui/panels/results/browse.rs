use super::ResultsPanel;
use crate::db::query::{CellValue, QueryResult, RowLocator, SortDirection, TablePage};
use crate::ui::components::icon;
use crate::ui::components::results::{self, GridEditConfig};
use gtk::prelude::*;
use gtk::{Box as GtkBox, Button, Entry, Orientation, SearchEntry, Separator};
use std::rc::Rc;

pub(super) struct BrowseBarWidgets {
    pub browse_bar: GtkBox,
    pub browse_separator: Separator,
    pub search_entry: SearchEntry,
    pub filter_entry: Entry,
    pub apply_filter_button: Button,
    pub reset_browse_button: Button,
    pub insert_row_button: Button,
    pub delete_row_button: Button,
}

pub(super) fn build_browse_bar() -> BrowseBarWidgets {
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

    BrowseBarWidgets {
        browse_bar,
        browse_separator,
        search_entry,
        filter_entry,
        apply_filter_button,
        reset_browse_button,
        insert_row_button,
        delete_row_button,
    }
}

impl ResultsPanel {
    pub(super) fn set_table_result(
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
}
