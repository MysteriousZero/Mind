use super::browse::build_browse_bar;
use super::{
    DeleteRowCallback, EditCellCallback, ExportCallback, LastResultCell, ResultsPanel,
    SortCallback, StrCallback, VoidCallback,
};
use crate::ui::components::icon;
use crate::ui::components::results::{ResultsGridHandle, explain_view};
use crate::ui::components::results_history::ResultsHistoryTabs;
use crate::ui::dialogs::export_dialog::ExportFormat;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, Label, Orientation, ScrolledWindow, Separator, Stack,
    StackSwitcher, TextView, WrapMode,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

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

    let bb = build_browse_bar();
    let browse_bar = bb.browse_bar;
    let browse_separator = bb.browse_separator;
    let search_entry = bb.search_entry;
    let filter_entry = bb.filter_entry;
    let apply_filter_button = bb.apply_filter_button;
    let reset_browse_button = bb.reset_browse_button;
    let insert_row_button = bb.insert_row_button;
    let delete_row_button = bb.delete_row_button;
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
    let last_result: LastResultCell = Rc::new(RefCell::new(None));
    let on_sort: SortCallback = Rc::new(RefCell::new(None));
    let on_search: StrCallback = Rc::new(RefCell::new(None));
    let on_filter: StrCallback = Rc::new(RefCell::new(None));
    let on_reset_browse: VoidCallback = Rc::new(RefCell::new(None));
    let active_grid: Rc<RefCell<Option<ResultsGridHandle>>> = Rc::new(RefCell::new(None));
    let on_edit_cell: EditCellCallback = Rc::new(RefCell::new(None));
    let on_insert_row: VoidCallback = Rc::new(RefCell::new(None));
    let on_delete_row: DeleteRowCallback = Rc::new(RefCell::new(None));
    let on_export: ExportCallback = Rc::new(RefCell::new(None));
    let on_edit_notice: StrCallback = Rc::new(RefCell::new(None));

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
