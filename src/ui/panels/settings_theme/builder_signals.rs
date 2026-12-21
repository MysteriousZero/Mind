use super::builder_state::ThemeUiState;
use super::helpers::rgba_to_hex;
use super::widgets::BuilderWidgets;
use crate::ui::theme::{ThemeManager, ThemeVariantKind, colors::is_dark_hex};
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) fn connect_builder_signals(
    b: &BuilderWidgets,
    s: &ThemeUiState,
    theme_mgr: &Rc<RefCell<ThemeManager>>,
) {
    let name_entry = b.name_entry.clone();
    let both_variants_btn = b.both_variants_btn.clone();
    let single_variant_btn = b.single_variant_btn.clone();
    let target_light_btn = b.target_light_btn.clone();
    let target_dark_btn = b.target_dark_btn.clone();
    let color_rows = b.color_rows.clone();
    let scheme_dropdown = b.scheme_dropdown.clone();
    let available_schemes = b.available_schemes.clone();
    let builder_feedback = &b.builder_feedback;
    let suppress_builder_sync = &s.suppress_builder_sync;
    let draft_theme = &s.draft_theme;
    let editing_dark = s.editing_dark.clone();
    let apply_preview = s.apply_preview.clone();
    let sync_builder_controls = s.sync_builder_controls.clone();
    let _ = theme_mgr;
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
}
