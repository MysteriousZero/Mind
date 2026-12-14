use crate::app::preferences::{AppPreferences, DEFAULT_THEME_ID};
use crate::ui::components::icon;
use crate::ui::theme::{
    ColorVar, CustomTheme, ThemeManager, ThemeSnapshot, ThemeVariantKind, colors::is_dark_hex,
    contrast_warnings, generate_theme_id,
};
use gtk::gio;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, ColorDialog, ColorDialogButton, DropDown, Entry, FileDialog,
    FileFilter, GestureClick, Grid, Label, Orientation, Separator, Stack, StringList, ToggleButton,
    Widget, Window, gdk,
};
use sourceview5::StyleSchemeManager;
use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;

fn button_content(icon_name: &str, text: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 6);
    row.set_valign(Align::Center);
    row.append(&icon::sized_image(icon_name, 14));
    row.append(&Label::new(Some(text)));
    row
}

fn setting_label(text: &str) -> Label {
    let title = Label::new(Some(text));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_valign(Align::Center);
    title
}

fn rgba_to_hex(rgba: &gdk::RGBA) -> String {
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        to_u8(rgba.red()),
        to_u8(rgba.green()),
        to_u8(rgba.blue())
    )
}

fn parse_rgba(hex: &str) -> gdk::RGBA {
    gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::BLACK)
}

fn theme_file_dialog(title: &str, accept_label: &str) -> FileDialog {
    let dialog = FileDialog::new();
    dialog.set_title(title);
    dialog.set_accept_label(Some(accept_label));
    dialog.set_modal(true);

    let toml_filter = FileFilter::new();
    toml_filter.set_name(Some("Mind theme files (*.toml)"));
    toml_filter.add_pattern("*.toml");

    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&toml_filter);
    dialog.set_filters(Some(&filters));
    dialog.set_default_filter(Some(&toml_filter));
    dialog
}

fn color_swatch_dot(hex: &str) -> GtkBox {
    let dot = GtkBox::new(Orientation::Horizontal, 0);
    dot.set_size_request(12, 12);
    dot.set_valign(Align::Center);
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&format!(
        "box {{ background-color: {hex}; border-radius: 6px; border: 1px solid alpha(currentColor, 0.25); }}"
    ));
    #[allow(deprecated)]
    dot.style_context()
        .add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    dot
}

fn swatch_strip(theme: &CustomTheme) -> GtkBox {
    let strip = GtkBox::new(Orientation::Horizontal, 3);
    strip.set_valign(Align::Center);
    let (is_dark, palette) = match theme.variant_kind {
        ThemeVariantKind::Single => (theme.single_dark, theme.preview_palette(theme.single_dark)),
        ThemeVariantKind::Both => (false, theme.preview_palette(false)),
    };
    for var in [
        ColorVar::WindowBg,
        ColorVar::HeaderbarBg,
        ColorVar::Accent,
        ColorVar::Fg,
    ] {
        let hex = palette.get(var).unwrap_or_else(|| var.default_hex(is_dark));
        strip.append(&color_swatch_dot(hex));
    }
    strip
}

fn slugify_filename(name: &str) -> String {
    let slug: String = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "custom-theme.toml".to_string()
    } else {
        format!("{trimmed}.toml")
    }
}

type AppearanceSyncFn = Rc<dyn Fn(&AppPreferences, Option<&ThemeSnapshot>)>;
type OpenBuilderFn = Rc<dyn Fn(CustomTheme, &str)>;

#[derive(Clone)]
pub struct AppearanceSettingsSection {
    pub root: GtkBox,
    sync_fn: AppearanceSyncFn,
    cancel_preview_fn: Rc<dyn Fn()>,
}

impl AppearanceSettingsSection {
    pub fn sync(&self, prefs: &AppPreferences, snapshot: Option<&ThemeSnapshot>) {
        (self.sync_fn)(prefs, snapshot);
    }

    pub fn cancel_preview(&self) {
        (self.cancel_preview_fn)();
    }

    pub fn build(
        initial_prefs: &AppPreferences,
        theme_mgr: Rc<RefCell<ThemeManager>>,
        page_anchor: &impl IsA<Widget>,
        emit_theme_id: impl Fn(String) + 'static,
    ) -> Self {
        let emit_theme_id = Rc::new(emit_theme_id);

        let root = GtkBox::new(Orientation::Vertical, 10);
        root.add_css_class("settings-card");

        let heading_row = GtkBox::new(Orientation::Horizontal, 8);
        heading_row.set_valign(Align::Center);
        let img = icon::sized_image("palette", 16);
        let heading = Label::new(Some("Appearance"));
        heading.set_xalign(0.0);
        heading.add_css_class("heading");
        heading_row.append(&img);
        heading_row.append(&heading);
        root.append(&heading_row);

        let stack = Stack::new();
        stack.set_hexpand(true);
        stack.set_vhomogeneous(false);
        root.append(&stack);

        // ------------------------------------------------------------------
        // Page 1: Overview (Mode switcher, Active theme, Saved themes list)
        // ------------------------------------------------------------------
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

        // ------------------------------------------------------------------
        // Page 2: Create / Edit Theme Builder
        // ------------------------------------------------------------------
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

        // ------------------------------------------------------------------
        // Reactive State & Callbacks
        // ------------------------------------------------------------------
        let snapshot_init = theme_mgr.borrow().snapshot();
        let scheme_presets_cache = Rc::new(RefCell::new(snapshot_init.scheme_presets.clone()));
        let themes_cache = Rc::new(RefCell::new(snapshot_init.themes.clone()));
        let active_id_state = Rc::new(RefCell::new(snapshot_init.active_theme_id.clone()));
        let suppress_overview_sync = Rc::new(Cell::new(false));
        let in_builder = Rc::new(Cell::new(false));

        let draft_theme = Rc::new(RefCell::new(CustomTheme::new_both(
            generate_theme_id(),
            "Custom Theme",
        )));
        let editing_dark = Rc::new(Cell::new(snapshot_init.is_dark));
        let suppress_builder_sync = Rc::new(Cell::new(false));

        let apply_preview: Rc<dyn Fn()> = {
            let theme_mgr = theme_mgr.clone();
            let draft_theme = draft_theme.clone();
            let editing_dark = editing_dark.clone();
            Rc::new(move || {
                let draft = draft_theme.borrow().clone();
                let force_dark = match draft.variant_kind {
                    ThemeVariantKind::Single => Some(draft.single_dark),
                    ThemeVariantKind::Both => Some(editing_dark.get()),
                };
                theme_mgr
                    .borrow_mut()
                    .set_preview(Some((draft, force_dark)));
            })
        };

        let sync_builder_controls: Rc<dyn Fn()> = {
            let suppress = suppress_builder_sync.clone();
            let draft_theme = draft_theme.clone();
            let editing_dark = editing_dark.clone();
            let name_entry = name_entry.clone();
            let both_variants_btn = both_variants_btn.clone();
            let single_variant_btn = single_variant_btn.clone();
            let palette_target_row = palette_target_row.clone();
            let target_light_btn = target_light_btn.clone();
            let target_dark_btn = target_dark_btn.clone();
            let color_rows = color_rows.clone();
            let scheme_dropdown = scheme_dropdown.clone();
            let available_schemes = available_schemes.clone();
            let builder_feedback = builder_feedback.clone();

            Rc::new(move || {
                suppress.set(true);
                let draft = draft_theme.borrow().clone();
                if name_entry.text().as_str() != draft.name {
                    name_entry.set_text(&draft.name);
                }

                let is_single = draft.variant_kind == ThemeVariantKind::Single;
                single_variant_btn.set_active(is_single);
                both_variants_btn.set_active(!is_single);
                palette_target_row.set_visible(!is_single);

                let dark_tab = if is_single {
                    draft.single_dark
                } else {
                    editing_dark.get()
                };
                target_dark_btn.set_active(dark_tab);
                target_light_btn.set_active(!dark_tab);

                let palette = draft.preview_palette(dark_tab);
                for (var, picker, reset_var_btn) in &color_rows {
                    let custom = palette.get(*var);
                    let hex = custom.unwrap_or_else(|| var.default_hex(dark_tab));
                    picker.set_rgba(&parse_rgba(hex));
                    reset_var_btn.set_sensitive(custom.is_some());
                }

                let selected_scheme_idx = palette
                    .editor_scheme
                    .as_deref()
                    .and_then(|s| available_schemes.iter().position(|item| item == s))
                    .map(|idx| (idx + 1) as u32)
                    .unwrap_or(0);
                scheme_dropdown.set_selected(selected_scheme_idx);

                let warnings = contrast_warnings(palette, dark_tab);
                if warnings.is_empty() {
                    builder_feedback.set_visible(false);
                } else {
                    builder_feedback.remove_css_class("error-label");
                    builder_feedback.add_css_class("plan-badge-warn");
                    builder_feedback.set_text(&warnings.join(" · "));
                    builder_feedback.set_visible(true);
                }
                suppress.set(false);
            })
        };

        let open_builder: OpenBuilderFn = {
            let in_builder = in_builder.clone();
            let stack = stack.clone();
            let builder_title = builder_title.clone();
            let draft_theme = draft_theme.clone();
            let editing_dark = editing_dark.clone();
            let theme_mgr = theme_mgr.clone();
            let sync_builder = sync_builder_controls.clone();
            let apply_preview = apply_preview.clone();

            Rc::new(move |theme: CustomTheme, title: &str| {
                builder_title.set_text(title);
                let current_dark = theme_mgr.borrow().is_dark();
                editing_dark.set(match theme.variant_kind {
                    ThemeVariantKind::Single => theme.single_dark,
                    ThemeVariantKind::Both => current_dark,
                });
                *draft_theme.borrow_mut() = theme;
                in_builder.set(true);
                stack.set_visible_child_name("builder");
                sync_builder();
                apply_preview();
            })
        };

        // Builder interaction signals
        {
            let suppress = suppress_builder_sync.clone();
            let draft_theme = draft_theme.clone();
            name_entry.connect_changed(move |entry| {
                if suppress.get() {
                    return;
                }
                draft_theme.borrow_mut().name = entry.text().to_string();
            });
        }

        {
            let suppress = suppress_builder_sync.clone();
            let draft_theme = draft_theme.clone();
            let editing_dark = editing_dark.clone();
            let sync_builder = sync_builder_controls.clone();
            let apply_preview = apply_preview.clone();

            both_variants_btn.connect_toggled(move |tb| {
                if suppress.get() || !tb.is_active() {
                    return;
                }
                {
                    let mut draft = draft_theme.borrow_mut();
                    if draft.variant_kind != ThemeVariantKind::Both {
                        draft.variant_kind = ThemeVariantKind::Both;
                        if draft.light.is_none()
                            && draft.dark.is_none()
                            && let Some(single) = draft.single.clone()
                        {
                            if draft.single_dark {
                                draft.dark = Some(single);
                            } else {
                                draft.light = Some(single);
                            }
                        }
                        if draft.light.is_none() {
                            draft.light = Some(Default::default());
                        }
                        if draft.dark.is_none() {
                            draft.dark = Some(Default::default());
                        }
                        editing_dark.set(draft.single_dark);
                    }
                }
                sync_builder();
                apply_preview();
            });
        }

        {
            let suppress = suppress_builder_sync.clone();
            let draft_theme = draft_theme.clone();
            let editing_dark = editing_dark.clone();
            let sync_builder = sync_builder_controls.clone();
            let apply_preview = apply_preview.clone();

            single_variant_btn.connect_toggled(move |tb| {
                if suppress.get() || !tb.is_active() {
                    return;
                }
                {
                    let mut draft = draft_theme.borrow_mut();
                    if draft.variant_kind != ThemeVariantKind::Single {
                        let source_dark = editing_dark.get();
                        let copied = draft.palette_for(source_dark).cloned().unwrap_or_default();
                        draft.variant_kind = ThemeVariantKind::Single;
                        draft.single_dark = source_dark;
                        if draft
                            .single
                            .as_ref()
                            .is_none_or(|p| p.is_css_empty() && p.editor_scheme.is_none())
                        {
                            draft.single = Some(copied);
                        }
                    }
                }
                sync_builder();
                apply_preview();
            });
        }

        {
            let suppress = suppress_builder_sync.clone();
            let draft_theme = draft_theme.clone();
            let editing_dark = editing_dark.clone();
            let sync_builder = sync_builder_controls.clone();
            let apply_preview = apply_preview.clone();
            target_light_btn.connect_toggled(move |tb| {
                if suppress.get() || !tb.is_active() {
                    return;
                }
                {
                    let mut draft = draft_theme.borrow_mut();
                    if draft.variant_kind == ThemeVariantKind::Single {
                        draft.single_dark = false;
                    } else {
                        editing_dark.set(false);
                    }
                }
                sync_builder();
                apply_preview();
            });
        }

        {
            let suppress = suppress_builder_sync.clone();
            let draft_theme = draft_theme.clone();
            let editing_dark = editing_dark.clone();
            let sync_builder = sync_builder_controls.clone();
            let apply_preview = apply_preview.clone();
            target_dark_btn.connect_toggled(move |tb| {
                if suppress.get() || !tb.is_active() {
                    return;
                }
                {
                    let mut draft = draft_theme.borrow_mut();
                    if draft.variant_kind == ThemeVariantKind::Single {
                        draft.single_dark = true;
                    } else {
                        editing_dark.set(true);
                    }
                }
                sync_builder();
                apply_preview();
            });
        }

        for (var, picker, reset_var_btn) in &color_rows {
            let var = *var;
            {
                let suppress = suppress_builder_sync.clone();
                let draft_theme = draft_theme.clone();
                let editing_dark = editing_dark.clone();
                let sync_builder = sync_builder_controls.clone();
                let apply_preview = apply_preview.clone();
                let feedback = builder_feedback.clone();

                picker.connect_rgba_notify(move |btn| {
                    if suppress.get() {
                        return;
                    }
                    let hex = rgba_to_hex(&btn.rgba());
                    let res = {
                        let mut draft = draft_theme.borrow_mut();
                        let res = draft
                            .editing_palette_mut(editing_dark.get())
                            .set(var, Some(hex.clone()));
                        if res.is_ok()
                            && draft.variant_kind == ThemeVariantKind::Single
                            && let Some(bg_hex) = draft
                                .single
                                .as_ref()
                                .and_then(|p| p.window_bg.as_deref().or(p.view_bg.as_deref()))
                            && let Some(dark) = is_dark_hex(bg_hex)
                        {
                            draft.single_dark = dark;
                        }
                        res
                    };
                    if let Err(err) = res {
                        feedback.add_css_class("error-label");
                        feedback.set_text(&err);
                        feedback.set_visible(true);
                    } else {
                        sync_builder();
                        apply_preview();
                    }
                });
            }
            {
                let draft_theme = draft_theme.clone();
                let editing_dark = editing_dark.clone();
                let sync_builder = sync_builder_controls.clone();
                let apply_preview = apply_preview.clone();
                reset_var_btn.connect_clicked(move |_| {
                    {
                        let mut draft = draft_theme.borrow_mut();
                        let _ = draft.editing_palette_mut(editing_dark.get()).set(var, None);
                        if draft.variant_kind == ThemeVariantKind::Single
                            && let Some(bg_hex) = draft
                                .single
                                .as_ref()
                                .and_then(|p| p.window_bg.as_deref().or(p.view_bg.as_deref()))
                            && let Some(dark) = is_dark_hex(bg_hex)
                        {
                            draft.single_dark = dark;
                        }
                    }
                    sync_builder();
                    apply_preview();
                });
            }
        }

        {
            let suppress = suppress_builder_sync.clone();
            let draft_theme = draft_theme.clone();
            let editing_dark = editing_dark.clone();
            let available_schemes = available_schemes.clone();
            let apply_preview = apply_preview.clone();
            scheme_dropdown.connect_selected_notify(move |dd| {
                if suppress.get() {
                    return;
                }
                let selected = dd.selected();
                let scheme = if selected == 0 {
                    None
                } else {
                    available_schemes.get((selected - 1) as usize).cloned()
                };
                draft_theme
                    .borrow_mut()
                    .editing_palette_mut(editing_dark.get())
                    .editor_scheme = scheme;
                apply_preview();
            });
        }

        let cancel_preview_fn: Rc<dyn Fn()> = {
            let in_builder = in_builder.clone();
            let stack = stack.clone();
            let theme_mgr = theme_mgr.clone();
            Rc::new(move || {
                if in_builder.get() {
                    in_builder.set(false);
                    stack.set_visible_child_name("overview");
                    theme_mgr.borrow_mut().set_preview(None);
                }
            })
        };

        {
            let cancel = cancel_preview_fn.clone();
            cancel_builder_btn.connect_clicked(move |_| {
                cancel();
            });
        }

        {
            let in_builder = in_builder.clone();
            let stack = stack.clone();
            let draft_theme = draft_theme.clone();
            let name_entry = name_entry.clone();
            let builder_feedback = builder_feedback.clone();
            let theme_mgr = theme_mgr.clone();
            let emit_theme_id = emit_theme_id.clone();

            save_builder_btn.connect_clicked(move |_| {
                let mut draft = draft_theme.borrow().clone();
                draft.name = name_entry.text().trim().to_string();
                let theme_id = draft.id.clone();
                if let Err(err) = theme_mgr.borrow_mut().upsert_theme(draft, true) {
                    builder_feedback.remove_css_class("plan-badge-warn");
                    builder_feedback.add_css_class("error-label");
                    builder_feedback.set_text(&err);
                    builder_feedback.set_visible(true);
                    return;
                }
                in_builder.set(false);
                stack.set_visible_child_name("overview");
                emit_theme_id(theme_id);
            });
        }

        // Overview action signals
        {
            let open_builder = open_builder.clone();
            create_theme_btn.connect_clicked(move |_| {
                let fresh = CustomTheme::new_both(generate_theme_id(), "");
                open_builder(fresh, "Create Theme");
            });
        }

        {
            let active_id_state = active_id_state.clone();
            let theme_mgr = theme_mgr.clone();
            let open_builder = open_builder.clone();
            customize_scheme_btn.connect_clicked(move |_| {
                let active_id = active_id_state.borrow().clone();
                let copy = theme_mgr.borrow_mut().duplicate_theme(Some(&active_id));
                open_builder(copy, "Create Theme");
            });
        }

        {
            let suppress = suppress_overview_sync.clone();
            let scheme_presets_cache = scheme_presets_cache.clone();
            let themes_cache = themes_cache.clone();
            let theme_mgr = theme_mgr.clone();
            let emit_theme_id = emit_theme_id.clone();
            theme_dropdown.connect_selected_notify(move |dd| {
                if suppress.get() {
                    return;
                }
                let selected = dd.selected() as usize;
                let presets = scheme_presets_cache.borrow();
                let preset_count = presets.len();
                let id = if selected == 0 {
                    DEFAULT_THEME_ID.to_string()
                } else if selected <= preset_count {
                    presets
                        .get(selected - 1)
                        .map(|t| t.id.clone())
                        .unwrap_or_else(|| DEFAULT_THEME_ID.to_string())
                } else {
                    themes_cache
                        .borrow()
                        .get(selected - 1 - preset_count)
                        .map(|t| t.id.clone())
                        .unwrap_or_else(|| DEFAULT_THEME_ID.to_string())
                };
                drop(presets);
                let resolved = theme_mgr.borrow_mut().set_active_theme(&id);
                emit_theme_id(resolved);
            });
        }

        {
            let page_anchor = page_anchor.as_ref().clone();
            let theme_mgr = theme_mgr.clone();
            let emit_theme_id = emit_theme_id.clone();
            let feedback = overview_feedback.clone();

            import_btn.connect_clicked(move |_| {
                let dialog = theme_file_dialog("Import Theme", "Import");
                let parent = page_anchor.root().and_downcast::<Window>();
                let theme_mgr = theme_mgr.clone();
                let emit_theme_id = emit_theme_id.clone();
                let feedback = feedback.clone();

                dialog.open(
                    parent.as_ref(),
                    None::<&gio::Cancellable>,
                    move |res| match res {
                        Ok(file) => {
                            let Some(path) = file.path() else {
                                return;
                            };
                            let Ok(contents) = fs::read_to_string(&path) else {
                                feedback.add_css_class("error-label");
                                feedback.set_text("Could not read selected theme file.");
                                feedback.set_visible(true);
                                return;
                            };
                            match theme_mgr
                                .borrow_mut()
                                .import_theme_from_str(&contents, true)
                            {
                                Ok(imported) => {
                                    feedback.set_visible(false);
                                    emit_theme_id(imported.id);
                                }
                                Err(err) => {
                                    feedback.add_css_class("error-label");
                                    feedback.set_text(&err);
                                    feedback.set_visible(true);
                                }
                            }
                        }
                        Err(err) if !crate::ui::dialogs::is_dialog_cancelled(&err) => {
                            feedback.add_css_class("error-label");
                            feedback.set_text(&format!("Import failed: {err}"));
                            feedback.set_visible(true);
                        }
                        Err(_) => {}
                    },
                );
            });
        }

        let rebuild_themes_list: Rc<dyn Fn()> = {
            let themes_list_box = themes_list_box.clone();
            let themes_cache = themes_cache.clone();
            let active_id_state = active_id_state.clone();
            let theme_mgr = theme_mgr.clone();
            let open_builder = open_builder.clone();
            let emit_theme_id = emit_theme_id.clone();
            let overview_feedback = overview_feedback.clone();
            let page_anchor = page_anchor.as_ref().clone();

            Rc::new(move || {
                while let Some(child) = themes_list_box.first_child() {
                    themes_list_box.remove(&child);
                }
                let themes = themes_cache.borrow().clone();
                let active_id = active_id_state.borrow().clone();

                if themes.is_empty() {
                    let empty_hint = Label::new(Some(
                        "No custom themes created yet. Click Create Theme to pick colors for Mind's CSS variables.",
                    ));
                    empty_hint.set_xalign(0.0);
                    empty_hint.set_wrap(true);
                    empty_hint.add_css_class("dim-label");
                    empty_hint.add_css_class("caption");
                    themes_list_box.append(&empty_hint);
                    return;
                }

                for theme in themes {
                    let row = GtkBox::new(Orientation::Horizontal, 8);
                    row.add_css_class("plan-row");
                    row.set_valign(Align::Center);

                    row.append(&swatch_strip(&theme));

                    let text_col = GtkBox::new(Orientation::Vertical, 1);
                    text_col.set_hexpand(true);
                    text_col.set_valign(Align::Center);

                    let name_lbl = Label::new(Some(&theme.name));
                    name_lbl.set_xalign(0.0);
                    let meta_str = match theme.variant_kind {
                        ThemeVariantKind::Both => "Light & Dark".to_string(),
                        ThemeVariantKind::Single if theme.single_dark => {
                            "Single variant · Dark".to_string()
                        }
                        ThemeVariantKind::Single => "Single variant · Light".to_string(),
                    };
                    let meta_lbl = Label::new(Some(&meta_str));
                    meta_lbl.set_xalign(0.0);
                    meta_lbl.add_css_class("dim-label");
                    meta_lbl.add_css_class("caption");
                    text_col.append(&name_lbl);
                    text_col.append(&meta_lbl);
                    row.append(&text_col);

                    // Click row title to activate that theme
                    {
                        let click = GestureClick::new();
                        let tid = theme.id.clone();
                        let theme_mgr = theme_mgr.clone();
                        let emit_theme_id = emit_theme_id.clone();
                        click.connect_pressed(move |_, _, _, _| {
                            let resolved = theme_mgr.borrow_mut().set_active_theme(&tid);
                            emit_theme_id(resolved);
                        });
                        text_col.add_controller(click);
                    }

                    if theme.id == active_id {
                        let badge = Label::new(Some("Active"));
                        badge.add_css_class("plan-badge");
                        badge.add_css_class("plan-badge-ok");
                        badge.set_valign(Align::Center);
                        row.append(&badge);
                    }

                    let edit_btn = Button::new();
                    edit_btn.set_child(Some(&icon::sized_image("pencil", 13)));
                    edit_btn.add_css_class("flat");
                    edit_btn.set_tooltip_text(Some("Edit theme"));
                    {
                        let open_builder = open_builder.clone();
                        let t = theme.clone();
                        edit_btn.connect_clicked(move |_| {
                            open_builder(t.clone(), "Edit Theme");
                        });
                    }

                    let dup_btn = Button::new();
                    dup_btn.set_child(Some(&icon::sized_image("copy", 13)));
                    dup_btn.add_css_class("flat");
                    dup_btn.set_tooltip_text(Some("Duplicate theme"));
                    {
                        let theme_mgr = theme_mgr.clone();
                        let open_builder = open_builder.clone();
                        let tid = theme.id.clone();
                        dup_btn.connect_clicked(move |_| {
                            let copy = theme_mgr.borrow_mut().duplicate_theme(Some(&tid));
                            open_builder(copy, "Create Theme");
                        });
                    }

                    let export_btn = Button::new();
                    export_btn.set_child(Some(&icon::sized_image("download", 13)));
                    export_btn.add_css_class("flat");
                    export_btn.set_tooltip_text(Some("Export theme as TOML"));
                    {
                        let t = theme.clone();
                        let page_anchor = page_anchor.clone();
                        let feedback = overview_feedback.clone();
                        export_btn.connect_clicked(move |_| {
                            let dialog = theme_file_dialog("Export Theme", "Export");
                            dialog.set_initial_name(Some(&slugify_filename(&t.name)));
                            let parent = page_anchor.root().and_downcast::<Window>();
                            let t = t.clone();
                            let feedback = feedback.clone();
                            dialog.save(parent.as_ref(), None::<&gio::Cancellable>, move |res| {
                                match res {
                                    Ok(file) => {
                                        let Some(path) = file.path() else {
                                            return;
                                        };
                                        match t.to_toml_string() {
                                            Ok(body) => {
                                                if let Err(err) = fs::write(&path, body) {
                                                    feedback.add_css_class("error-label");
                                                    feedback.set_text(&format!(
                                                        "Failed to write {}: {err}",
                                                        path.display()
                                                    ));
                                                    feedback.set_visible(true);
                                                } else {
                                                    feedback.set_visible(false);
                                                }
                                            }
                                            Err(err) => {
                                                feedback.add_css_class("error-label");
                                                feedback.set_text(&err);
                                                feedback.set_visible(true);
                                            }
                                        }
                                    }
                                    Err(err) if !crate::ui::dialogs::is_dialog_cancelled(&err) => {
                                        feedback.add_css_class("error-label");
                                        feedback.set_text(&format!("Export failed: {err}"));
                                        feedback.set_visible(true);
                                    }
                                    Err(_) => {}
                                }
                            });
                        });
                    }

                    let delete_btn = Button::new();
                    delete_btn.set_child(Some(&icon::sized_image("trash-2", 13)));
                    delete_btn.add_css_class("flat");
                    delete_btn.set_tooltip_text(Some("Delete theme"));
                    {
                        let tid = theme.id.clone();
                        let theme_mgr = theme_mgr.clone();
                        let emit_theme_id = emit_theme_id.clone();
                        let feedback = overview_feedback.clone();
                        delete_btn.connect_clicked(move |_| {
                            if let Err(err) = theme_mgr.borrow_mut().delete_theme(&tid) {
                                feedback.add_css_class("error-label");
                                feedback.set_text(&err);
                                feedback.set_visible(true);
                                return;
                            }
                            feedback.set_visible(false);
                            let next_id = theme_mgr.borrow().active_theme_id().to_string();
                            emit_theme_id(next_id);
                        });
                    }

                    row.append(&edit_btn);
                    row.append(&dup_btn);
                    row.append(&export_btn);
                    row.append(&delete_btn);
                    themes_list_box.append(&row);
                }
            })
        };

        let sync_fn: AppearanceSyncFn = {
            let suppress = suppress_overview_sync.clone();
            let scheme_presets_cache = scheme_presets_cache.clone();
            let themes_cache = themes_cache.clone();
            let active_id_state = active_id_state.clone();
            let theme_model = theme_model.clone();
            let theme_dropdown = theme_dropdown.clone();
            let customize_scheme_btn = customize_scheme_btn.clone();
            let single_mode_notice = single_mode_notice.clone();
            let rebuild_themes_list = rebuild_themes_list.clone();

            Rc::new(
                move |prefs: &AppPreferences, snapshot: Option<&ThemeSnapshot>| {
                    suppress.set(true);
                    if let Some(snap) = snapshot {
                        *scheme_presets_cache.borrow_mut() = snap.scheme_presets.clone();
                        *themes_cache.borrow_mut() = snap.themes.clone();
                        *active_id_state.borrow_mut() = snap.active_theme_id.clone();
                        single_mode_notice.set_visible(snap.single_variant_active);
                    } else {
                        *active_id_state.borrow_mut() = prefs.theme_id.clone();
                    }

                    let presets = scheme_presets_cache.borrow();
                    let themes = themes_cache.borrow();
                    let mut labels: Vec<String> =
                        Vec::with_capacity(1 + presets.len() + themes.len());
                    labels.push("Default".to_string());
                    for p in presets.iter() {
                        let tag = match p.variant_kind {
                            ThemeVariantKind::Both => "SQL Scheme · Light & Dark",
                            ThemeVariantKind::Single => "SQL Scheme · Single",
                        };
                        labels.push(format!("{} ({tag})", p.name));
                    }
                    for t in themes.iter() {
                        let tag = match t.variant_kind {
                            ThemeVariantKind::Both => "Light & Dark",
                            ThemeVariantKind::Single => "Single",
                        };
                        labels.push(format!("{} ({tag})", t.name));
                    }
                    let str_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    theme_model.splice(0, theme_model.n_items(), &str_refs);

                    let active_id = active_id_state.borrow().clone();
                    let is_builtin_scheme = presets.iter().any(|p| p.id == active_id);
                    customize_scheme_btn.set_visible(is_builtin_scheme);

                    let selected_idx = if active_id == DEFAULT_THEME_ID {
                        0
                    } else if let Some(idx) = presets.iter().position(|p| p.id == active_id) {
                        (idx + 1) as u32
                    } else if let Some(idx) = themes.iter().position(|t| t.id == active_id) {
                        (1 + presets.len() + idx) as u32
                    } else {
                        0
                    };
                    theme_dropdown.set_selected(selected_idx);
                    drop(presets);
                    drop(themes);

                    rebuild_themes_list();
                    suppress.set(false);
                },
            )
        };

        sync_fn(initial_prefs, Some(&snapshot_init));

        Self {
            root,
            sync_fn,
            cancel_preview_fn,
        }
    }
}
