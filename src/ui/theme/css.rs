use super::colors;
use super::colors::ColorPalette;
use super::css_rules::append_popover_and_accent_css;

/// Emits CSS overrides strictly for variables the user explicitly customized. Uncustomized
/// variables remain completely untouched by Adwaita's Light/Dark defaults.
pub fn generate_palette_css(palette: &ColorPalette) -> String {
    if palette.is_css_empty() {
        return String::new();
    }

    let mut css = String::new();
    if let Some(c) = &palette.accent {
        let accent_fg = if colors::is_dark_hex(c).unwrap_or(true) {
            "#ffffff"
        } else {
            "#111111"
        };
        css.push_str(&format!(
            "@define-color accent_bg_color {c};\n\
             @define-color accent_fg_color {accent_fg};\n\
             @define-color accent_color {c};\n\
             @define-color theme_selected_bg_color {c};\n\
             @define-color theme_selected_fg_color {accent_fg};\n"
        ));
    }
    if let Some(c) = &palette.window_bg {
        css.push_str(&format!(
            "@define-color window_bg_color {c};\n@define-color theme_bg_color {c};\n@define-color dialog_bg_color {c};\n"
        ));
    }
    if let Some(c) = &palette.view_bg {
        css.push_str(&format!(
            "@define-color view_bg_color {c};\n@define-color theme_base_color {c};\n@define-color popover_bg_color {c};\n"
        ));
    }
    if let Some(c) = &palette.sidebar_bg {
        css.push_str(&format!("@define-color sidebar_bg_color {c};\n"));
    }
    if let Some(c) = &palette.headerbar_bg {
        css.push_str(&format!("@define-color headerbar_bg_color {c};\n"));
    }
    if let Some(c) = &palette.card_bg {
        css.push_str(&format!("@define-color card_bg_color {c};\n"));
    }
    if let Some(c) = &palette.fg {
        css.push_str(&format!(
            "@define-color window_fg_color {c};\n@define-color view_fg_color {c};\n@define-color headerbar_fg_color {c};\n@define-color sidebar_fg_color {c};\n@define-color theme_fg_color {c};\n@define-color theme_text_color {c};\n"
        ));
    }
    if let Some(c) = &palette.success {
        css.push_str(&format!("@define-color mind_ok_color {c};\n"));
    }
    if let Some(c) = &palette.warning {
        css.push_str(&format!("@define-color mind_warn_color {c};\n"));
    }
    if let Some(c) = &palette.error {
        css.push_str(&format!(
            "@define-color mind_error_color {c};\n@define-color error_color {c};\n"
        ));
    }

    // Windows and dialogs
    if palette.window_bg.is_some() || palette.fg.is_some() {
        css.push_str("window.background, dialog { ");
        if palette.window_bg.is_some() {
            css.push_str("background-color: @window_bg_color; ");
        }
        if palette.fg.is_some() {
            css.push_str("color: @window_fg_color; ");
        }
        css.push_str("}\n");
    }

    // Header bar, tab strip, toolbars, and status bar
    if palette.headerbar_bg.is_some() || palette.fg.is_some() {
        css.push_str(
            "headerbar, .editor-tab-bar, .results-toolbar, .results-subbar, .status-bar { ",
        );
        if palette.headerbar_bg.is_some() {
            css.push_str("background-color: @headerbar_bg_color; background-image: none; ");
        }
        if palette.fg.is_some() {
            css.push_str("color: @headerbar_fg_color; ");
        }
        css.push_str("}\n");
    }

    // Sidebar / Schema explorer
    if palette.sidebar_bg.is_some() || palette.fg.is_some() {
        css.push_str(".schema-explorer, listview.schema-tree { ");
        if palette.sidebar_bg.is_some() {
            css.push_str("background-color: @sidebar_bg_color; ");
        }
        if palette.fg.is_some() {
            css.push_str("color: @sidebar_fg_color; ");
        }
        css.push_str("}\n");
    }

    // Editor, Messages textview, History/Saved ListBoxes, result grid, and inputs
    if palette.view_bg.is_some() || palette.fg.is_some() {
        css.push_str(
            "textview, textview > text, textview > border, list, \
             columnview.results-table, columnview.results-table > listview { ",
        );
        if palette.view_bg.is_some() {
            css.push_str("background-color: @view_bg_color; ");
        }
        if palette.fg.is_some() {
            css.push_str("color: @view_fg_color; ");
        }
        css.push_str("}\n");
        css.push_str("list > row { background-color: transparent; ");
        if palette.fg.is_some() {
            css.push_str("color: @view_fg_color; ");
        }
        css.push_str(
            "}\nlist > row:hover:not(:selected) { background-color: alpha(currentColor, 0.06); }\n",
        );
        css.push_str("entry, searchentry, spinbutton { background-image: none; ");
        if palette.view_bg.is_some() {
            css.push_str("background-color: @view_bg_color; ");
        }
        if palette.fg.is_some() {
            css.push_str("color: @view_fg_color; ");
        }
        css.push_str("border-color: alpha(currentColor, 0.22); }\n");
    }

    // Raised buttons, dropdowns, popovers, switches (unchecked), and active tabs
    if palette.card_bg.is_some()
        || palette.view_bg.is_some()
        || palette.window_bg.is_some()
        || palette.fg.is_some()
    {
        let surface_var = if palette.card_bg.is_some() {
            "@card_bg_color"
        } else if palette.view_bg.is_some() {
            "@view_bg_color"
        } else {
            "@window_bg_color"
        };
        let has_surface =
            palette.card_bg.is_some() || palette.view_bg.is_some() || palette.window_bg.is_some();

        // Dropdown trigger buttons and standard raised buttons/toggles
        css.push_str(
            "button:not(.flat):not(.suggested-action):not(.destructive-action):not(.dbms-tab):not(.dbms-tab-muted):not(.minimize):not(.maximize):not(.close):not(:checked), \
             stackswitcher > button:not(:checked), \
             dropdown > button, \
             dropdown > button:backdrop, \
             menubutton:not(.connection-switcher-btn) > button:not(.flat) { \
             background-image: none; box-shadow: none; border-color: alpha(currentColor, 0.20); ",
        );
        if has_surface {
            css.push_str(&format!("background-color: {surface_var}; "));
        }
        if palette.fg.is_some() {
            css.push_str("color: @window_fg_color; ");
        }
        css.push_str("}\n");

        css.push_str(
            "button:not(.flat):not(.suggested-action):not(.destructive-action):not(.dbms-tab):not(.dbms-tab-muted):not(.minimize):not(.maximize):not(.close):not(:checked):hover, \
             stackswitcher > button:not(:checked):hover, \
             dropdown > button:hover { background-image: none; border-color: alpha(currentColor, 0.34); }\n",
        );

        css.push_str(
            "button.flat { background-image: none; box-shadow: none; } \
             button.flat:hover { background-color: alpha(currentColor, 0.08); } \
             button.flat:checked { background-color: alpha(currentColor, 0.14); }\n\
             windowcontrols button, \
             windowcontrols button:hover, \
             windowcontrols button:active, \
             windowcontrols button:checked, \
             windowcontrols button:backdrop, \
             windowcontrols button:disabled { \
             background-color: transparent; background-image: none; border: none; box-shadow: none; }\n\
             windowcontrols button:hover > image { background-color: alpha(currentColor, 0.10); }\n\
             windowcontrols button:active > image, \
             windowcontrols button:checked > image { background-color: alpha(currentColor, 0.18); }\n",
        );

        append_popover_and_accent_css(&mut css, palette, surface_var, has_surface, true);
    } else {
        append_popover_and_accent_css(&mut css, palette, "@window_bg_color", false, false);
    }

    css
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::colors::ColorVar;

    #[test]
    fn emits_empty_css_by_default_and_partial_rules_when_customized() {
        let mut palette = ColorPalette::default();
        assert_eq!(generate_palette_css(&palette), "");

        palette
            .set(ColorVar::Accent, Some("#8b5cf6".to_string()))
            .expect("accent");
        let css = generate_palette_css(&palette);
        assert!(css.contains("@define-color accent_color #8b5cf6;"));
        assert!(css.contains("switch:checked"));
        assert!(css.contains("button.toggle:checked"));
        assert!(css.contains("stackswitcher > button:checked"));
        assert!(css.contains("headerbar button.panel-toggle-active"));
        assert!(css.contains(".editor-tab.active"));
        assert!(!css.contains("window.background"));
        assert!(!css.contains("headerbar,"));

        palette
            .set(ColorVar::ViewBg, Some("#1e293b".to_string()))
            .expect("view");
        let css_view = generate_palette_css(&palette);
        assert!(css_view.contains("dropdown > button"));
        assert!(css_view.contains("dropdown > button:backdrop"));
        assert!(css_view.contains("dropdown popover listview"));
        assert!(css_view.contains("popover > arrow"));
        assert!(css_view.contains("popover > contents"));
        assert!(css_view.contains("textview, textview > text"));
        assert!(css_view.contains("list > row"));
        assert!(css_view.contains(":not(.minimize):not(.maximize):not(.close)"));
        assert!(css_view.contains("windowcontrols button,"));
        assert!(css_view.contains("background-color: transparent;"));
    }
}
