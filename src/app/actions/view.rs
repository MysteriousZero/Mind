use super::view_zoom::install_toolbar_and_zoom_actions;
use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Button, CssProvider, STYLE_PROVIDER_PRIORITY_APPLICATION};
use std::rc::Rc;

use crate::app::preferences::{DEFAULT_ZOOM_PERCENT, MAX_ZOOM_PERCENT, MIN_ZOOM_PERCENT};
use crate::ui::components::icon;
use crate::ui::components::view_menu::ViewMenuPanel;
use crate::ui::theme::ThemeMode;

fn sync_theme_button(theme_button: &Button, is_dark: bool) {
    if is_dark {
        theme_button.set_child(Some(&icon::image("moon")));
        crate::ui::components::header_bar::set_button_tooltip_and_label(
            theme_button,
            "Switch to light mode",
        );
    } else {
        theme_button.set_child(Some(&icon::image("sun")));
        crate::ui::components::header_bar::set_button_tooltip_and_label(
            theme_button,
            "Switch to dark mode",
        );
    }
}

pub(super) fn apply_zoom_css(zoom_css: &CssProvider, zoom_percent: u32) {
    if zoom_percent == DEFAULT_ZOOM_PERCENT {
        zoom_css.load_from_string("");
    } else {
        let rem = zoom_percent as f64 / 100.0;
        zoom_css.load_from_string(&format!(".workspace-zoom {{ font-size: {rem:.2}rem; }}"));
    }
}

pub(super) fn sync_view_menu_zoom(panel: &ViewMenuPanel, zoom_percent: u32) {
    panel.zoom_reset_btn.set_label(&format!("{zoom_percent}%"));
    panel
        .zoom_out_btn
        .set_sensitive(zoom_percent > MIN_ZOOM_PERCENT);
    panel
        .zoom_in_btn
        .set_sensitive(zoom_percent < MAX_ZOOM_PERCENT);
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
                crate::ui::components::header_bar::set_button_tooltip_and_label(
                    &button,
                    hide_tooltip,
                );
            } else {
                button.remove_css_class("panel-toggle-active");
                crate::ui::components::header_bar::set_button_tooltip_and_label(
                    &button,
                    show_tooltip,
                );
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

pub fn install(ctx: &super::InstallActionsContext<'_>) {
    let window = ctx.window;
    let state = ctx.state;
    let editor_panel = ctx.editor_panel;
    let results_panel = ctx.results_panel;
    let schema_panel = ctx.schema_panel;
    let schema_button = ctx.schema_button;
    let results_button = ctx.results_button;
    let theme_button = ctx.theme_button;
    let view_menu = ctx.view_menu;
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

    let initial_snapshot = state.theme.borrow().snapshot();
    editor_panel.apply_theme(&initial_snapshot);
    sync_theme_button(theme_button, initial_snapshot.is_dark);

    let theme_mode_action = gio::SimpleAction::new_stateful(
        "theme-mode",
        Some(gtk::glib::VariantTy::STRING),
        &initial_snapshot.mode.as_str().to_variant(),
    );
    window.add_action(&theme_mode_action);

    {
        let prefs_state = state.preferences.clone();
        let editor_for_theme = editor_panel.clone();
        let theme_button_for_cb = theme_button.clone();
        let mode_action_for_cb = theme_mode_action.clone();
        state.theme.borrow_mut().connect_changed(move |snapshot| {
            mode_action_for_cb.set_state(&snapshot.mode.as_str().to_variant());
            sync_theme_button(&theme_button_for_cb, snapshot.is_dark);
            editor_for_theme.apply_theme(snapshot);
            let prefs_snapshot = prefs_state.borrow().clone();
            editor_for_theme.sync_settings_preferences(&prefs_snapshot, Some(snapshot));
        });
    }

    let apply_theme_mode: Rc<dyn Fn(ThemeMode)> = {
        let theme_state = state.theme.clone();
        let prefs_state = state.preferences.clone();

        Rc::new(move |mode: ThemeMode| {
            {
                let mut prefs = prefs_state.borrow_mut();
                prefs.theme_mode = mode;
                if let Err(error) = prefs.save() {
                    eprintln!("Failed to save theme mode preference: {error}");
                }
            }
            theme_state.borrow_mut().set_mode(mode);
        })
    };

    {
        let apply_theme = apply_theme_mode.clone();
        theme_mode_action.connect_activate(move |_, param| {
            if let Some(mode_str) = param.and_then(|v| v.str())
                && let Some(mode) = ThemeMode::from_str_opt(mode_str)
            {
                apply_theme(mode);
            }
        });
    }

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

    install_toolbar_and_zoom_actions(ctx, &zoom_css);
}
