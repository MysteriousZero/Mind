use super::settings_general::GeneralControls;
use crate::app::preferences::DEFAULT_EDITOR_FONT_SIZE;
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, DropDown, Grid, Label, Orientation, Switch};

const TAB_WIDTH_LABELS: [&str; 3] = ["2 spaces", "4 spaces", "8 spaces"];
const PAGE_SIZE_LABELS: [&str; 5] = ["25 rows", "50 rows", "100 rows", "250 rows", "500 rows"];

pub(super) fn card_box() -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 10);
    card.add_css_class("settings-card");
    card
}

pub(super) fn section_heading(icon_name: &str, text: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 8);
    row.set_valign(Align::Center);
    let img = icon::sized_image(icon_name, 16);
    let label = Label::new(Some(text));
    label.set_xalign(0.0);
    label.add_css_class("heading");
    row.append(&img);
    row.append(&label);
    row
}

pub(super) fn button_content(icon_name: &str, text: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 6);
    row.set_valign(Align::Center);
    row.append(&icon::sized_image(icon_name, 14));
    row.append(&Label::new(Some(text)));
    row
}

pub(super) fn setting_label(text: &str) -> Label {
    let title = Label::new(Some(text));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_valign(Align::Center);
    title
}

pub(super) fn toggle_row(title: &str) -> (GtkBox, Switch) {
    let row = GtkBox::new(Orientation::Horizontal, 16);
    row.set_valign(Align::Center);

    let switch = Switch::new();
    switch.add_css_class("view-switch");
    switch.set_valign(Align::Center);

    row.append(&setting_label(title));
    row.append(&switch);
    (row, switch)
}

pub(super) fn build_general_cards(general_page: &GtkBox, reset_btn: Button) -> GeneralControls {
    // SQL Editor card
    let editor_card = card_box();
    editor_card.append(&section_heading("code-2", "SQL Editor"));

    let editor_grid = Grid::new();
    editor_grid.set_row_spacing(10);
    editor_grid.set_column_spacing(16);

    let font_controls = GtkBox::new(Orientation::Horizontal, 2);
    font_controls.set_valign(Align::Center);
    font_controls.set_halign(Align::End);

    let font_dec_btn = Button::with_label("-");
    font_dec_btn.add_css_class("view-zoom-btn");
    font_dec_btn.set_tooltip_text(Some("Decrease font size"));

    let font_reset_btn = Button::with_label(&format!("{DEFAULT_EDITOR_FONT_SIZE}pt"));
    font_reset_btn.add_css_class("flat");
    font_reset_btn.add_css_class("view-zoom-value");
    font_reset_btn.set_tooltip_text(Some("Reset font size to default"));

    let font_inc_btn = Button::with_label("+");
    font_inc_btn.add_css_class("view-zoom-btn");
    font_inc_btn.set_tooltip_text(Some("Increase font size"));

    font_controls.append(&font_dec_btn);
    font_controls.append(&font_reset_btn);
    font_controls.append(&font_inc_btn);

    let tab_dropdown = DropDown::from_strings(&TAB_WIDTH_LABELS);
    tab_dropdown.set_valign(Align::Center);

    editor_grid.attach(&setting_label("Font size"), 0, 0, 1, 1);
    editor_grid.attach(&font_controls, 1, 0, 1, 1);
    editor_grid.attach(&setting_label("Indentation width"), 0, 1, 1, 1);
    editor_grid.attach(&tab_dropdown, 1, 1, 1, 1);
    editor_card.append(&editor_grid);

    let (spaces_row, spaces_switch) = toggle_row("Insert spaces instead of tabs");
    let (line_numbers_row, line_numbers_switch) = toggle_row("Show line numbers");
    let (current_line_row, current_line_switch) = toggle_row("Highlight current line");
    let (auto_indent_row, auto_indent_switch) = toggle_row("Auto-indent new lines");
    let (toolbar_row, toolbar_switch) = toggle_row("Show floating editor action toolbar");
    editor_card.append(&spaces_row);
    editor_card.append(&line_numbers_row);
    editor_card.append(&current_line_row);
    editor_card.append(&auto_indent_row);
    editor_card.append(&toolbar_row);
    general_page.append(&editor_card);

    // Data Browser & Workspace card
    let workspace_card = card_box();
    workspace_card.append(&section_heading("table", "Data Browser & Workspace"));

    let browser_grid = Grid::new();
    browser_grid.set_row_spacing(10);
    browser_grid.set_column_spacing(16);

    let page_size_dropdown = DropDown::from_strings(&PAGE_SIZE_LABELS);
    page_size_dropdown.set_valign(Align::Center);
    browser_grid.attach(&setting_label("Rows per page"), 0, 0, 1, 1);
    browser_grid.attach(&page_size_dropdown, 1, 0, 1, 1);
    workspace_card.append(&browser_grid);

    let (restore_row, restore_switch) = toggle_row("Reopen last database workspace on startup");
    workspace_card.append(&restore_row);
    general_page.append(&workspace_card);
    GeneralControls {
        font_dec_btn,
        font_reset_btn,
        font_inc_btn,
        tab_dropdown,
        spaces_switch,
        line_numbers_switch,
        current_line_switch,
        auto_indent_switch,
        toolbar_switch,
        page_size_dropdown,
        restore_switch,
        reset_btn,
    }
}
