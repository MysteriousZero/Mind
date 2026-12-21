use super::view::{apply_zoom_css, sync_view_menu_zoom};
use crate::app::preferences::{
    DEFAULT_ZOOM_PERCENT, MAX_ZOOM_PERCENT, MIN_ZOOM_PERCENT, ZOOM_STEP_PERCENT,
};
use gtk::CssProvider;
use gtk::gio;
use gtk::prelude::*;
use std::rc::Rc;

pub(super) fn install_toolbar_and_zoom_actions(
    ctx: &super::InstallActionsContext<'_>,
    zoom_css: &CssProvider,
) {
    let window = ctx.window;
    let state = ctx.state;
    let editor_panel = ctx.editor_panel;
    let schema_panel = ctx.schema_panel;
    let results_panel = ctx.results_panel;
    let view_menu = ctx.view_menu;
    // Set floating SQL editor toolbar visibility.
    let set_toolbar_visible: Rc<dyn Fn(bool)> = {
        let prefs_state = state.preferences.clone();
        let editor = editor_panel.clone();
        let view_menu_opt = view_menu.cloned();

        Rc::new(move |visible: bool| {
            let updated = {
                let mut prefs = prefs_state.borrow_mut();
                if prefs.show_editor_toolbar == visible {
                    return;
                }
                prefs.show_editor_toolbar = visible;
                prefs.clone()
            };
            if let Err(error) = updated.save() {
                eprintln!("Failed to save preferences: {error}");
            }
            editor.apply_preferences(&updated);
            editor.sync_settings_preferences(&updated, None);
            if let Some(panel) = &view_menu_opt
                && panel.toolbar_switch.is_active() != visible
            {
                panel.toolbar_switch.set_active(visible);
            }
        })
    };

    {
        let toggle_toolbar_action = gio::SimpleAction::new("toggle-editor-toolbar", None);
        let prefs_state = state.preferences.clone();
        let set_toolbar = set_toolbar_visible.clone();
        toggle_toolbar_action.connect_activate(move |_, _| {
            let next = !prefs_state.borrow().show_editor_toolbar;
            set_toolbar(next);
        });
        window.add_action(&toggle_toolbar_action);
    }

    // Zoom controls.
    let set_zoom: Rc<dyn Fn(u32)> = {
        let prefs_state = state.preferences.clone();
        let editor = editor_panel.clone();
        let zoom_css = zoom_css.clone();
        let view_menu_opt = view_menu.cloned();

        Rc::new(move |target_zoom: u32| {
            let clamped = target_zoom.clamp(MIN_ZOOM_PERCENT, MAX_ZOOM_PERCENT);
            let updated = {
                let mut prefs = prefs_state.borrow_mut();
                prefs.zoom_percent = clamped;
                prefs.clone()
            };
            if let Err(error) = updated.save() {
                eprintln!("Failed to save preferences: {error}");
            }
            apply_zoom_css(&zoom_css, clamped);
            editor.apply_preferences(&updated);
            editor.sync_settings_preferences(&updated, None);
            if let Some(panel) = &view_menu_opt {
                sync_view_menu_zoom(panel, clamped);
            }
        })
    };

    {
        let zoom_in = gio::SimpleAction::new("zoom-in", None);
        let prefs_state = state.preferences.clone();
        let set_zoom = set_zoom.clone();
        zoom_in.connect_activate(move |_, _| {
            let current = prefs_state.borrow().zoom_percent;
            set_zoom(current.saturating_add(ZOOM_STEP_PERCENT));
        });
        window.add_action(&zoom_in);
    }
    {
        let zoom_out = gio::SimpleAction::new("zoom-out", None);
        let prefs_state = state.preferences.clone();
        let set_zoom = set_zoom.clone();
        zoom_out.connect_activate(move |_, _| {
            let current = prefs_state.borrow().zoom_percent;
            set_zoom(current.saturating_sub(ZOOM_STEP_PERCENT));
        });
        window.add_action(&zoom_out);
    }
    {
        let zoom_reset = gio::SimpleAction::new("zoom-reset", None);
        let set_zoom = set_zoom.clone();
        zoom_reset.connect_activate(move |_, _| {
            set_zoom(DEFAULT_ZOOM_PERCENT);
        });
        window.add_action(&zoom_reset);
    }

    if let Some(panel) = view_menu {
        {
            let prefs_state = state.preferences.clone();
            let set_toolbar = set_toolbar_visible.clone();
            panel.toolbar_switch.connect_active_notify(move |sw| {
                if prefs_state.borrow().show_editor_toolbar != sw.is_active() {
                    set_toolbar(sw.is_active());
                }
            });
        }

        panel.zoom_out_btn.set_action_name(Some("win.zoom-out"));
        panel.zoom_reset_btn.set_action_name(Some("win.zoom-reset"));
        panel.zoom_in_btn.set_action_name(Some("win.zoom-in"));

        let panel_sync = panel.clone();
        let schema_root = schema_panel.root.clone();
        let results_root = results_panel.root.clone();
        let prefs_sync = state.preferences.clone();
        panel.set_on_show(move || {
            let schema_vis = schema_root.is_visible();
            if panel_sync.schema_switch.is_active() != schema_vis {
                panel_sync.schema_switch.set_active(schema_vis);
            }
            let results_vis = results_root.is_visible();
            if panel_sync.results_switch.is_active() != results_vis {
                panel_sync.results_switch.set_active(results_vis);
            }
            let prefs = prefs_sync.borrow();
            if panel_sync.toolbar_switch.is_active() != prefs.show_editor_toolbar {
                panel_sync
                    .toolbar_switch
                    .set_active(prefs.show_editor_toolbar);
            }
            sync_view_menu_zoom(&panel_sync, prefs.zoom_percent);
        });
    }

    // Open dedicated Settings workspace panel (General or Shortcuts page).
    let install_open_settings = |action_name: &str, section: Option<&'static str>| {
        let action = gio::SimpleAction::new(action_name, None);
        let win = window.clone();
        let state = state.clone();
        let editor = editor_panel.clone();
        let zoom_css_apply = zoom_css.clone();
        let view_menu_apply = view_menu.cloned();

        action.connect_activate(move |_, _| {
            let win_apply = win.clone();
            let initial = state.preferences.borrow().clone();
            let theme_mgr = state.theme.clone();
            let state_apply = state.clone();
            let editor_apply = editor.clone();
            let zoom_css_done = zoom_css_apply.clone();
            let view_menu_done = view_menu_apply.clone();

            editor.open_settings_tab_section(initial, theme_mgr, section, move |updated| {
                *state_apply.preferences.borrow_mut() = updated.clone();
                if let Err(error) = updated.save() {
                    eprintln!("Failed to save preferences: {error}");
                }
                {
                    let mut theme = state_apply.theme.borrow_mut();
                    if theme.mode() != updated.theme_mode {
                        theme.set_mode(updated.theme_mode);
                    }
                }
                apply_zoom_css(&zoom_css_done, updated.zoom_percent);
                if let Some(panel) = &view_menu_done {
                    sync_view_menu_zoom(panel, updated.zoom_percent);
                }
                if let Some(app) = win_apply.application() {
                    crate::app::shortcuts::apply_to_application(&app, &updated.shortcuts);
                }
                editor_apply.apply_preferences(updated);
            });
        });

        window.add_action(&action);
    };

    install_open_settings("preferences", Some("general"));
    install_open_settings("preferences-shortcuts", Some("shortcuts"));
}
