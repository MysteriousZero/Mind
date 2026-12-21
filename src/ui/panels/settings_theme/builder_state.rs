use super::helpers::{OpenBuilderFn, parse_rgba};
use super::widgets::BuilderWidgets;
use crate::ui::theme::{
    CustomTheme, ThemeManager, ThemeSnapshot, ThemeVariantKind, contrast_warnings,
    generate_theme_id,
};
use gtk::Stack;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct ThemeUiState {
    pub scheme_presets_cache: Rc<RefCell<Vec<CustomTheme>>>,
    pub themes_cache: Rc<RefCell<Vec<CustomTheme>>>,
    pub active_id_state: Rc<RefCell<String>>,
    pub suppress_overview_sync: Rc<Cell<bool>>,
    pub in_builder: Rc<Cell<bool>>,
    pub draft_theme: Rc<RefCell<CustomTheme>>,
    pub editing_dark: Rc<Cell<bool>>,
    pub suppress_builder_sync: Rc<Cell<bool>>,
    pub apply_preview: Rc<dyn Fn()>,
    pub sync_builder_controls: Rc<dyn Fn()>,
    pub open_builder: OpenBuilderFn,
}

pub(super) fn build_state(
    snapshot_init: &ThemeSnapshot,
    theme_mgr: &Rc<RefCell<ThemeManager>>,
    stack: &Stack,
    b: &BuilderWidgets,
) -> ThemeUiState {
    let name_entry = b.name_entry.clone();
    let both_variants_btn = b.both_variants_btn.clone();
    let single_variant_btn = b.single_variant_btn.clone();
    let palette_target_row = b.palette_target_row.clone();
    let target_light_btn = b.target_light_btn.clone();
    let target_dark_btn = b.target_dark_btn.clone();
    let color_rows = b.color_rows.clone();
    let scheme_dropdown = b.scheme_dropdown.clone();
    let available_schemes = b.available_schemes.clone();
    let builder_feedback = b.builder_feedback.clone();
    let builder_title = b.builder_title.clone();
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
    ThemeUiState {
        scheme_presets_cache,
        themes_cache,
        active_id_state,
        suppress_overview_sync,
        in_builder,
        draft_theme,
        editing_dark,
        suppress_builder_sync,
        apply_preview,
        sync_builder_controls,
        open_builder,
    }
}
