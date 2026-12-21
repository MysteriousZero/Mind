use super::helpers::{button_content, setting_label};
use crate::ui::components::icon;
use crate::ui::theme::ColorVar;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, ColorDialog, ColorDialogButton, DropDown, Entry, Grid, Label,
    Orientation, Separator, Stack, StringList, ToggleButton,
};
use sourceview5::StyleSchemeManager;

pub(super) struct OverviewWidgets {
    pub single_mode_notice: Label,
    pub theme_model: StringList,
    pub theme_dropdown: DropDown,
    pub customize_scheme_btn: Button,
    pub create_theme_btn: Button,
    pub import_btn: Button,
    pub themes_list_box: GtkBox,
    pub overview_feedback: Label,
}

pub(super) struct BuilderWidgets {
    pub builder_title: Label,
    pub cancel_builder_btn: Button,
    pub save_builder_btn: Button,
    pub name_entry: Entry,
    pub both_variants_btn: ToggleButton,
    pub single_variant_btn: ToggleButton,
    pub palette_target_row: GtkBox,
    pub target_light_btn: ToggleButton,
    pub target_dark_btn: ToggleButton,
    pub color_rows: Vec<(ColorVar, ColorDialogButton, Button)>,
    pub available_schemes: Vec<String>,
    pub scheme_dropdown: DropDown,
    pub builder_feedback: Label,
}

pub(super) fn build_overview_page(stack: &Stack) -> OverviewWidgets {
    let overview_box = GtkBox::new(Orientation::Vertical, 12);

    let mode_row = GtkBox::new(Orientation::Horizontal, 16);
    mode_row.set_valign(Align::Center);
    mode_row.append(&setting_label("Color mode"));

    let theme_switcher = GtkBox::new(Orientation::Horizontal, 0);
    theme_switcher.add_css_class("linked");
    theme_switcher.set_valign(Align::Center);

    let light_btn = ToggleButton::new();
    light_btn.set_child(Some(&button_content("sun", "Light")));
    light_btn.set_action_name(Some("win.theme-mode"));
    light_btn.set_action_target_value(Some(&"light".to_variant()));

    let dark_btn = ToggleButton::new();
    dark_btn.set_child(Some(&button_content("moon", "Dark")));
    dark_btn.set_action_name(Some("win.theme-mode"));
    dark_btn.set_action_target_value(Some(&"dark".to_variant()));

    let system_btn = ToggleButton::new();
    system_btn.set_child(Some(&button_content("monitor", "System")));
    system_btn.set_action_name(Some("win.theme-mode"));
    system_btn.set_action_target_value(Some(&"system".to_variant()));

    theme_switcher.append(&light_btn);
    theme_switcher.append(&dark_btn);
    theme_switcher.append(&system_btn);
    mode_row.append(&theme_switcher);
    overview_box.append(&mode_row);

    let single_mode_notice = Label::new(Some(
        "Active theme has one fixed variant. Switch back to Default or a Light & Dark theme to follow mode changes.",
    ));
    single_mode_notice.set_xalign(0.0);
    single_mode_notice.set_wrap(true);
    single_mode_notice.add_css_class("dim-label");
    single_mode_notice.add_css_class("caption");
    single_mode_notice.set_visible(false);
    overview_box.append(&single_mode_notice);

    overview_box.append(&Separator::new(Orientation::Horizontal));

    let theme_row = GtkBox::new(Orientation::Horizontal, 8);
    theme_row.set_valign(Align::Center);
    theme_row.append(&setting_label("Active theme"));

    let theme_model = StringList::new(&["Default"]);
    let theme_dropdown = DropDown::new(Some(theme_model.clone()), gtk::Expression::NONE);
    theme_dropdown.set_valign(Align::Center);

    let customize_scheme_btn = Button::new();
    customize_scheme_btn.set_child(Some(&icon::sized_image("copy", 13)));
    customize_scheme_btn.add_css_class("flat");
    customize_scheme_btn.set_valign(Align::Center);
    customize_scheme_btn.set_tooltip_text(Some(
        "Duplicate active SQL scheme preset into a custom theme",
    ));
    customize_scheme_btn.set_visible(false);

    let create_theme_btn = Button::new();
    create_theme_btn.set_child(Some(&button_content("plus", "Create Theme")));
    create_theme_btn.add_css_class("suggested-action");
    create_theme_btn.set_valign(Align::Center);

    let import_btn = Button::new();
    import_btn.set_child(Some(&button_content("upload", "Import…")));
    import_btn.add_css_class("flat");
    import_btn.set_valign(Align::Center);

    theme_row.append(&theme_dropdown);
    theme_row.append(&customize_scheme_btn);
    theme_row.append(&create_theme_btn);
    theme_row.append(&import_btn);
    overview_box.append(&theme_row);

    let themes_list_box = GtkBox::new(Orientation::Vertical, 6);
    overview_box.append(&themes_list_box);

    let overview_feedback = Label::new(None);
    overview_feedback.set_xalign(0.0);
    overview_feedback.set_wrap(true);
    overview_feedback.add_css_class("caption");
    overview_feedback.set_visible(false);
    overview_box.append(&overview_feedback);

    stack.add_named(&overview_box, Some("overview"));
    OverviewWidgets {
        single_mode_notice,
        theme_model,
        theme_dropdown,
        customize_scheme_btn,
        create_theme_btn,
        import_btn,
        themes_list_box,
        overview_feedback,
    }
}

pub(super) fn build_builder_page(stack: &Stack) -> BuilderWidgets {
    let builder_box = GtkBox::new(Orientation::Vertical, 12);

    let builder_header = GtkBox::new(Orientation::Horizontal, 8);
    builder_header.set_valign(Align::Center);

    let builder_title = Label::new(Some("Create Theme"));
    builder_title.set_xalign(0.0);
    builder_title.set_hexpand(true);
    builder_title.add_css_class("heading");

    let cancel_builder_btn = Button::with_label("Cancel");
    let save_builder_btn = Button::with_label("Save Theme");
    save_builder_btn.add_css_class("suggested-action");

    builder_header.append(&builder_title);
    builder_header.append(&cancel_builder_btn);
    builder_header.append(&save_builder_btn);
    builder_box.append(&builder_header);

    builder_box.append(&Separator::new(Orientation::Horizontal));

    let name_row = GtkBox::new(Orientation::Horizontal, 16);
    name_row.set_valign(Align::Center);
    name_row.append(&setting_label("Theme name"));
    let name_entry = Entry::new();
    name_entry.set_placeholder_text(Some("e.g. Ocean Dusk"));
    name_entry.set_width_chars(24);
    name_row.append(&name_entry);
    builder_box.append(&name_row);

    // User chooses between Both (Light & Dark variants) or Single variant only
    let kind_row = GtkBox::new(Orientation::Horizontal, 16);
    kind_row.set_valign(Align::Center);
    kind_row.append(&setting_label("Variants"));

    let kind_switcher = GtkBox::new(Orientation::Horizontal, 0);
    kind_switcher.add_css_class("linked");
    let both_variants_btn = ToggleButton::with_label("Light & Dark");
    both_variants_btn.set_tooltip_text(Some(
        "Create separate Light and Dark color sets that adapt with Color mode",
    ));
    let single_variant_btn = ToggleButton::with_label("Single variant");
    single_variant_btn.set_group(Some(&both_variants_btn));
    single_variant_btn.set_tooltip_text(Some(
        "Create a single fixed color palette without Light and Dark variants",
    ));
    both_variants_btn.set_active(true);
    kind_switcher.append(&both_variants_btn);
    kind_switcher.append(&single_variant_btn);
    kind_row.append(&kind_switcher);
    builder_box.append(&kind_row);

    // Sub-controls: for "Both" shows [Light | Dark] tab to edit; for "Single" shows [Light | Dark] base style
    let palette_target_row = GtkBox::new(Orientation::Horizontal, 16);
    palette_target_row.set_valign(Align::Center);
    let palette_target_label = setting_label("Editing variant");

    let palette_variant_box = GtkBox::new(Orientation::Horizontal, 0);
    palette_variant_box.add_css_class("linked");
    let target_light_btn = ToggleButton::with_label("Light");
    let target_dark_btn = ToggleButton::with_label("Dark");
    target_dark_btn.set_group(Some(&target_light_btn));
    palette_variant_box.append(&target_light_btn);
    palette_variant_box.append(&target_dark_btn);

    palette_target_row.append(&palette_target_label);
    palette_target_row.append(&palette_variant_box);
    builder_box.append(&palette_target_row);

    builder_box.append(&Separator::new(Orientation::Horizontal));

    let color_dialog = ColorDialog::builder()
        .with_alpha(false)
        .modal(true)
        .title("Select Color")
        .build();

    let colors_grid = Grid::new();
    colors_grid.set_row_spacing(8);
    colors_grid.set_column_spacing(12);

    let mut color_rows: Vec<(ColorVar, ColorDialogButton, Button)> = Vec::new();
    for (idx, var) in ColorVar::ALL.iter().copied().enumerate() {
        let label_col = GtkBox::new(Orientation::Vertical, 1);
        label_col.set_hexpand(true);
        label_col.set_valign(Align::Center);

        let name_lbl = Label::new(Some(var.label()));
        name_lbl.set_xalign(0.0);
        let var_lbl = Label::new(Some(var.css_var()));
        var_lbl.set_xalign(0.0);
        var_lbl.add_css_class("dim-label");
        var_lbl.add_css_class("caption");
        label_col.append(&name_lbl);
        label_col.append(&var_lbl);

        let picker = ColorDialogButton::new(Some(color_dialog.clone()));
        picker.set_valign(Align::Center);

        let reset_var_btn = Button::new();
        reset_var_btn.set_child(Some(&icon::sized_image("rotate-ccw", 13)));
        reset_var_btn.add_css_class("flat");
        reset_var_btn.set_valign(Align::Center);
        reset_var_btn.set_tooltip_text(Some("Reset variable to default"));

        colors_grid.attach(&label_col, 0, idx as i32, 1, 1);
        colors_grid.attach(&picker, 1, idx as i32, 1, 1);
        colors_grid.attach(&reset_var_btn, 2, idx as i32, 1, 1);
        color_rows.push((var, picker, reset_var_btn));
    }

    let mut available_schemes: Vec<String> = StyleSchemeManager::new()
        .scheme_ids()
        .into_iter()
        .map(|s| s.to_string())
        .collect();
    available_schemes.sort();
    let mut scheme_labels = vec!["Default (Follow Base)".to_string()];
    scheme_labels.extend(available_schemes.iter().cloned());
    let scheme_str_refs: Vec<&str> = scheme_labels.iter().map(String::as_str).collect();
    let scheme_dropdown = DropDown::from_strings(&scheme_str_refs);
    scheme_dropdown.set_valign(Align::Center);

    let scheme_row_idx = ColorVar::ALL.len() as i32;
    colors_grid.attach(&setting_label("SQL editor scheme"), 0, scheme_row_idx, 1, 1);
    colors_grid.attach(&scheme_dropdown, 1, scheme_row_idx, 2, 1);

    builder_box.append(&colors_grid);

    let builder_feedback = Label::new(None);
    builder_feedback.set_xalign(0.0);
    builder_feedback.set_wrap(true);
    builder_feedback.add_css_class("caption");
    builder_feedback.set_visible(false);
    builder_box.append(&builder_feedback);

    stack.add_named(&builder_box, Some("builder"));
    stack.set_visible_child_name("overview");
    BuilderWidgets {
        builder_title,
        cancel_builder_btn,
        save_builder_btn,
        name_entry,
        both_variants_btn,
        single_variant_btn,
        palette_target_row,
        target_light_btn,
        target_dark_btn,
        color_rows,
        available_schemes,
        scheme_dropdown,
        builder_feedback,
    }
}
