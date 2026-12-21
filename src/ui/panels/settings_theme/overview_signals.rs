use super::builder_state::ThemeUiState;
use super::helpers::{AppearanceSyncFn, theme_file_dialog};
use super::widgets::OverviewWidgets;
use crate::app::preferences::{AppPreferences, DEFAULT_THEME_ID};
use crate::ui::theme::{
    CustomTheme, ThemeManager, ThemeSnapshot, ThemeVariantKind, generate_theme_id,
};
use gtk::gio;
use gtk::prelude::*;
use gtk::{Widget, Window};
use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

pub(super) fn connect_overview_signals(
    o: &OverviewWidgets,
    s: &ThemeUiState,
    theme_mgr: &Rc<RefCell<ThemeManager>>,
    page_anchor: &Widget,
    emit_theme_id: &Rc<dyn Fn(String)>,
    rebuild_themes_list: Rc<dyn Fn()>,
) -> AppearanceSyncFn {
    let create_theme_btn = o.create_theme_btn.clone();
    let customize_scheme_btn = o.customize_scheme_btn.clone();
    let theme_dropdown = o.theme_dropdown.clone();
    let theme_model = o.theme_model.clone();
    let single_mode_notice = o.single_mode_notice.clone();
    let import_btn = o.import_btn.clone();
    let overview_feedback = o.overview_feedback.clone();

    let open_builder = s.open_builder.clone();
    let active_id_state = s.active_id_state.clone();
    let suppress_overview_sync = s.suppress_overview_sync.clone();
    let scheme_presets_cache = s.scheme_presets_cache.clone();
    let themes_cache = s.themes_cache.clone();
    let theme_mgr = theme_mgr.clone();
    let emit_theme_id = emit_theme_id.clone();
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
        let page_anchor = page_anchor.clone();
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
                let mut labels: Vec<String> = Vec::with_capacity(1 + presets.len() + themes.len());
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
    sync_fn
}
