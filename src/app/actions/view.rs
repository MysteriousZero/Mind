use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Button, CssProvider, STYLE_PROVIDER_PRIORITY_APPLICATION};
use std::rc::Rc;

use crate::app::preferences::{
    DEFAULT_ZOOM_PERCENT, MAX_ZOOM_PERCENT, MIN_ZOOM_PERCENT, ZOOM_STEP_PERCENT,
};
use crate::app::state::AppState;
use crate::ui::components::icon;
use crate::ui::components::view_menu::ViewMenuPanel;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
use crate::ui::theme::ThemeMode;

fn sync_theme_button(theme_button: &Button, is_dark: bool) {
    if is_dark {
        theme_button.set_child(Some(&icon::image("moon")));
        theme_button.set_tooltip_text(Some("Switch to light mode"));
    } else {
        theme_button.set_child(Some(&icon::image("sun")));
        theme_button.set_tooltip_text(Some("Switch to dark mode"));
    }
}

fn apply_zoom_css(zoom_css: &CssProvider, zoom_percent: u32) {
    if zoom_percent == DEFAULT_ZOOM_PERCENT {
        zoom_css.load_from_string("");
    } else {
        let rem = zoom_percent as f64 / 100.0;
        zoom_css.load_from_string(&format!(".workspace-zoom {{ font-size: {rem:.2}rem; }}"));
    }
}

fn sync_view_menu_zoom(panel: &ViewMenuPanel, zoom_percent: u32) {
    panel.zoom_reset_btn.set_label(&format!("{zoom_percent}%"));
    panel
        .zoom_out_btn
        .set_sensitive(zoom_percent > MIN_ZOOM_PERCENT);
    panel
        .zoom_in_btn
        .set_sensitive(zoom_percent < MAX_ZOOM_PERCENT);
}

fn sync_view_menu_theme(panel: &ViewMenuPanel, mode: ThemeMode) {
    match mode {
        ThemeMode::System => {
            if !panel.system_btn.is_active() {
                panel.system_btn.set_active(true);
            }
        }
        ThemeMode::Light => {
            if !panel.light_btn.is_active() {
                panel.light_btn.set_active(true);
            }
        }
        ThemeMode::Dark => {
            if !panel.dark_btn.is_active() {
                panel.dark_btn.set_active(true);
            }
        }
    }
}

fn install_panel_toggle(
    window: &ApplicationWindow,
    action_name: &str,
    panel_root: &gtk::Widget,
    button: &Button,
    switch: Option<&gtk::Switch>,
    show_tooltip: &'static str,
    hide_tooltip: &'static str,
) {
    let action = gio::SimpleAction::new(action_name, None);
    let root_for_action = panel_root.clone();
    action.connect_activate(move |_, _| {
        root_for_action.set_visible(!root_for_action.is_visible());
    });
    window.add_action(&action);
    button.set_action_name(Some(&format!("win.{action_name}")));

    let sync_controls = {
        let button = button.clone();
        let switch = switch.cloned();
        move |visible: bool| {
            if visible {
                button.add_css_class("panel-toggle-active");
                button.set_tooltip_text(Some(hide_tooltip));
            } else {
                button.remove_css_class("panel-toggle-active");
                button.set_tooltip_text(Some(show_tooltip));
            }
            if let Some(sw) = &switch
                && sw.is_active() != visible
            {
                sw.set_active(visible);
            }
        }
    };

    sync_controls(panel_root.is_visible());
    panel_root.connect_visible_notify(move |widget| {
        sync_controls(widget.is_visible());
    });

    if let Some(sw) = switch {
        let root_for_switch = panel_root.clone();
        sw.connect_active_notify(move |sw| {
            if root_for_switch.is_visible() != sw.is_active() {
                root_for_switch.set_visible(sw.is_active());
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    editor_panel: &EditorPanel,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
    schema_button: &Button,
    results_button: &Button,
    theme_button: &Button,
    view_menu: Option<&ViewMenuPanel>,
) {
    let zoom_css = CssProvider::new();
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &zoom_css,
            STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
    apply_zoom_css(&zoom_css, state.preferences.borrow().zoom_percent);

    install_panel_toggle(
        window,
        "toggle-schema",
        schema_panel.root.upcast_ref(),
        schema_button,
        view_menu.map(|m| &m.schema_switch),
        "Show Schema Browser",
        "Hide Schema Browser",
    );

    install_panel_toggle(
        window,
        "toggle-results",
        results_panel.root.upcast_ref(),
        results_button,
        view_menu.map(|m| &m.results_switch),
        "Show Results Panel",
        "Hide Results Panel",
    );

    // Open results panel directly to Query History tab.
    {
        let show_history_action = gio::SimpleAction::new("show-history", None);
        let panel = results_panel.clone();

        show_history_action.connect_activate(move |_, _| {
            panel.show_history_tab();
        });

        window.add_action(&show_history_action);
    }

    let apply_theme_mode: Rc<dyn Fn(ThemeMode)> = {
        let theme_state = state.theme.clone();
        let prefs_state = state.preferences.clone();
        let editor_for_theme = editor_panel.clone();
        let theme_button_for_action = theme_button.clone();
        let view_menu_opt = view_menu.cloned();

        Rc::new(move |mode: ThemeMode| {
            let mut theme = theme_state.borrow_mut();
            match theme.set_mode(mode) {
                Ok(()) => {
                    prefs_state.borrow_mut().theme = theme.mode();
                    editor_for_theme.sync_settings_preferences(&prefs_state.borrow());
                    sync_theme_button(&theme_button_for_action, theme.is_dark());
                    if let Some(panel) = &view_menu_opt {
                        sync_view_menu_theme(panel, theme.mode());
                    }
                }
                Err(error) => {
                    eprintln!("Failed to save theme preference: {error}");
                }
            }
        })
    };

    // Toggle light/dark theme.
    {
        let toggle_theme_action = gio::SimpleAction::new("toggle-theme", None);
        let theme_state = state.theme.clone();
        let apply_theme = apply_theme_mode.clone();

        toggle_theme_action.connect_activate(move |_, _| {
            let next_mode = if theme_state.borrow().is_dark() {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            };
            apply_theme(next_mode);
        });

        window.add_action(&toggle_theme_action);
        theme_button.set_action_name(Some("win.toggle-theme"));
    }

    // Set explicit appearance mode (System / Light / Dark).
    {
        let set_theme_action =
            gio::SimpleAction::new("set-theme", Some(gtk::glib::VariantTy::STRING));
        let apply_theme = apply_theme_mode.clone();
        set_theme_action.connect_activate(move |_, param| {
            let Some(mode_str) = param.and_then(|v| v.str()) else {
                return;
            };
            let mode = match mode_str {
                "light" => ThemeMode::Light,
                "dark" => ThemeMode::Dark,
                _ => ThemeMode::System,
            };
            apply_theme(mode);
        });
        window.add_action(&set_theme_action);
    }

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
            editor.sync_settings_preferences(&updated);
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
            editor.sync_settings_preferences(&updated);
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

        for (btn, target_mode) in [
            (&panel.system_btn, ThemeMode::System),
            (&panel.light_btn, ThemeMode::Light),
            (&panel.dark_btn, ThemeMode::Dark),
        ] {
            let theme_state = state.theme.clone();
            let apply_theme = apply_theme_mode.clone();
            btn.connect_toggled(move |tb| {
                if tb.is_active() && theme_state.borrow().mode() != target_mode {
                    apply_theme(target_mode);
                }
            });
        }

        let panel_sync = panel.clone();
        let schema_root = schema_panel.root.clone();
        let results_root = results_panel.root.clone();
        let prefs_sync = state.preferences.clone();
        let theme_sync = state.theme.clone();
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
                panel_sync.toolbar_switch.set_active(prefs.show_editor_toolbar);
            }
            sync_view_menu_zoom(&panel_sync, prefs.zoom_percent);
            sync_view_menu_theme(&panel_sync, theme_sync.borrow().mode());
        });
    }

    // Open dedicated Settings workspace panel (General or Shortcuts page).
    let install_open_settings = |action_name: &str, section: Option<&'static str>| {
        let action = gio::SimpleAction::new(action_name, None);
        let win = window.clone();
        let state = state.clone();
        let editor = editor_panel.clone();
        let theme_btn = theme_button.clone();
        let zoom_css_apply = zoom_css.clone();
        let view_menu_apply = view_menu.cloned();

        action.connect_activate(move |_, _| {
            let initial = state.preferences.borrow().clone();
            let win_apply = win.clone();
            let state_apply = state.clone();
            let editor_apply = editor.clone();
            let theme_btn_apply = theme_btn.clone();
            let zoom_css_done = zoom_css_apply.clone();
            let view_menu_done = view_menu_apply.clone();

            editor.open_settings_tab_section(initial, section, move |updated| {
                *state_apply.preferences.borrow_mut() = updated.clone();
                if let Err(error) = updated.save() {
                    eprintln!("Failed to save preferences: {error}");
                }
                {
                    let mut theme = state_apply.theme.borrow_mut();
                    if theme.mode() != updated.theme {
                        let _ = theme.set_mode(updated.theme);
                        sync_theme_button(&theme_btn_apply, theme.is_dark());
                    }
                }
                apply_zoom_css(&zoom_css_done, updated.zoom_percent);
                if let Some(panel) = &view_menu_done {
                    sync_view_menu_zoom(panel, updated.zoom_percent);
                    sync_view_menu_theme(panel, updated.theme);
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
