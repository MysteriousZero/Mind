use super::colors::ColorPalette;

pub(super) fn append_popover_and_accent_css(
    css: &mut String,
    palette: &ColorPalette,
    surface_var: &str,
    has_surface: bool,
    has_surface_or_fg: bool,
) {
    if has_surface_or_fg {
        css.push_str(
            "popover > arrow, popover.background > arrow, popover.menu > arrow { \
             background-image: none; ",
        );
        if has_surface {
            css.push_str(&format!("background-color: {surface_var}; "));
        }
        css.push_str("}\n");

        css.push_str(
            "popover > contents, popover.background > contents, popover.menu > contents, \
             dropdown > popover.menu.background > contents, dropdown popover > contents { \
             background-image: none; border: 1px solid alpha(currentColor, 0.18); ",
        );
        if has_surface {
            css.push_str(&format!("background-color: {surface_var}; "));
        }
        if palette.fg.is_some() {
            css.push_str("color: @window_fg_color; ");
        }
        css.push_str("}\n");

        css.push_str(
            "popover listview, popover listview.view, popover listview:backdrop, \
             dropdown popover listview, dropdown popover listview.view, dropdown popover listview:backdrop { \
             background-color: transparent; background-image: none; color: inherit; }\n\
             dropdown popover .dropdown-searchbar { border-bottom-color: alpha(currentColor, 0.16); }\n\
             popover modelbutton, popover listview > row, dropdown popover listview > row { \
             color: inherit; border-radius: 5px; }\n\
             popover modelbutton:hover, dropdown popover listview > row:hover { \
             background-color: alpha(currentColor, 0.08); }\n",
        );
        if palette.accent.is_none() {
            css.push_str(
                "dropdown popover listview > row.activatable:selected, \
                 dropdown popover listview > row.activatable:selected:hover { \
                 color: inherit; background-color: alpha(currentColor, 0.12); }\n",
            );
        }

        // Unchecked switches adapt to custom palette instead of hardcoded gray Adwaita track
        css.push_str(
            "switch:not(:checked) { background-color: alpha(currentColor, 0.20); background-image: none; border-color: alpha(currentColor, 0.24); }\n",
        );
        if has_surface {
            css.push_str(&format!(
                "switch > slider {{ background-color: {surface_var}; background-image: none; }}\n"
            ));
        }

        // Unchecked checkbuttons adapt cleanly
        css.push_str(
            "checkbutton:not(:checked) > check { background-image: none; border-color: alpha(currentColor, 0.34); ",
        );
        if has_surface {
            css.push_str(&format!("background-color: {surface_var}; "));
        }
        css.push_str("}\n");

        // Workspace tabs & fallback active toggles when accent is unset
        if palette.view_bg.is_some() || palette.card_bg.is_some() || palette.fg.is_some() {
            let tab_active_bg = if palette.view_bg.is_some() {
                "@view_bg_color"
            } else {
                "@card_bg_color"
            };
            css.push_str(".editor-tab { ");
            if palette.fg.is_some() {
                css.push_str("color: @window_fg_color; ");
            }
            css.push_str("}\n.editor-tab.active { ");
            if palette.view_bg.is_some() || palette.card_bg.is_some() {
                css.push_str(&format!("background-color: {tab_active_bg}; "));
            }
            if palette.fg.is_some() {
                css.push_str("color: @window_fg_color; ");
            }
            css.push_str("}\n");
        }
        if palette.accent.is_none() {
            css.push_str(
                "button.toggle:checked:not(.flat):not(.dbms-tab), \
                 .linked > button:checked:not(.flat):not(.dbms-tab), \
                 stackswitcher > button:checked, \
                 dropdown > button:checked { \
                 background-color: alpha(currentColor, 0.16); background-image: none; box-shadow: none; }\n",
            );
        }
    }

    // Accent styling across buttons, switches, toggles, checkbuttons, tabs, and selections
    if palette.accent.is_some() {
        css.push_str(
            "headerbar button.panel-toggle-active, \
             headerbar button.panel-toggle-active image { color: @accent_color; }\n\
             button.suggested-action { \
             background-color: @accent_bg_color; color: @accent_fg_color; \
             background-image: none; border-color: @accent_bg_color; box-shadow: none; }\n\
             button.suggested-action label, button.suggested-action image { color: @accent_fg_color; }\n\
             switch:checked, switch:checked:backdrop { \
             background-color: @accent_bg_color; background-image: none; border-color: @accent_bg_color; }\n\
             checkbutton:checked > check { \
             background-color: @accent_bg_color; background-image: none; border-color: @accent_bg_color; color: @accent_fg_color; }\n\
             button.toggle:checked:not(.flat):not(.dbms-tab), \
             .linked > button:checked:not(.flat):not(.dbms-tab), \
             stackswitcher > button:checked, \
             dropdown > button:checked, \
             button.toggle:checked:not(.flat):not(.dbms-tab):hover, \
             .linked > button:checked:not(.flat):not(.dbms-tab):hover, \
             stackswitcher > button:checked:hover, \
             button.toggle:checked:not(.flat):not(.dbms-tab):backdrop, \
             .linked > button:checked:not(.flat):not(.dbms-tab):backdrop, \
             stackswitcher > button:checked:backdrop { \
             background-color: @accent_bg_color; color: @accent_fg_color; \
             background-image: none; border-color: @accent_bg_color; box-shadow: none; }\n\
             button.toggle:checked:not(.flat):not(.dbms-tab) label, \
             button.toggle:checked:not(.flat):not(.dbms-tab) image, \
             .linked > button:checked:not(.flat):not(.dbms-tab) label, \
             .linked > button:checked:not(.flat):not(.dbms-tab) image, \
             stackswitcher > button:checked label, \
             stackswitcher > button:checked image, \
             dropdown > button:checked label, \
             dropdown > button:checked image { color: @accent_fg_color; }\n",
        );
        if palette.view_bg.is_none() && palette.card_bg.is_none() {
            css.push_str(
                ".editor-tab.active { background-color: alpha(@accent_bg_color, 0.18); border-color: alpha(@accent_color, 0.50); box-shadow: inset 0 -2px 0 @accent_color; }\n",
            );
        } else {
            css.push_str(
                ".editor-tab.active { border-color: alpha(@accent_color, 0.50); box-shadow: inset 0 -2px 0 @accent_color; }\n",
            );
        }
        css.push_str(
            "list > row:selected, listview > row:selected, columnview.results-table row:selected, \
             dropdown popover listview > row:selected, \
             dropdown popover listview > row.activatable:selected, \
             dropdown popover listview > row.activatable:selected:hover { \
             color: inherit; background-color: alpha(@accent_bg_color, 0.26); }\n\
             entry:focus-within, spinbutton:focus-within, dropdown > button:focus { \
             outline-color: alpha(@accent_bg_color, 0.55); border-color: @accent_bg_color; }\n",
        );
    }
}
