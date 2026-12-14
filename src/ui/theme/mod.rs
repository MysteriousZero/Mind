pub mod colors;
pub mod schemes;

pub use colors::{
    ColorPalette, ColorVar, CustomTheme, ThemeMode, ThemeVariantKind, contrast_warnings,
    delete_user_theme, generate_theme_id, load_user_themes, save_user_theme,
};
pub use schemes::{SCHEME_THEME_PREFIX, discover_scheme_presets};

use crate::app::preferences::{AppPreferences, DEFAULT_THEME_ID};
use gtk::gio;
use gtk::prelude::*;
use gtk::{CssProvider, InterfaceColorScheme, STYLE_PROVIDER_PRIORITY_USER, Settings, gdk};
use sourceview5::StyleSchemeManager;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const PORTAL_BUS_NAME: &str = "org.freedesktop.portal.Desktop";
const PORTAL_OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_SETTINGS_IFACE: &str = "org.freedesktop.portal.Settings";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeSnapshot {
    pub mode: ThemeMode,
    pub active_theme_id: String,
    pub scheme_presets: Vec<CustomTheme>,
    pub themes: Vec<CustomTheme>,
    pub is_dark: bool,
    pub single_variant_active: bool,
    pub editor_scheme: String,
    pub palette: Option<ColorPalette>,
}

type ThemeChangedCallback = Rc<dyn Fn(&ThemeSnapshot)>;

pub struct ThemeManager {
    settings: Settings,
    portal_proxy: Option<gio::DBusProxy>,
    fallback_system_dark: bool,
    themes_dir: PathBuf,
    scheme_presets: Vec<CustomTheme>,
    themes: Vec<CustomTheme>,
    active_theme_id: String,
    mode: ThemeMode,
    preview: Option<(CustomTheme, Option<bool>)>,
    provider: CssProvider,
    on_change: Vec<ThemeChangedCallback>,
}

impl ThemeManager {
    pub fn new(prefs: &AppPreferences) -> Self {
        Self::from_dir(AppPreferences::themes_dir(), prefs)
    }

    pub fn from_dir(themes_dir: PathBuf, prefs: &AppPreferences) -> Self {
        let settings = Settings::default().expect("No GTK settings available");
        // Snapshot initial GTK setting once ONLY as fallback when the XDG portal is unavailable.
        let fallback_system_dark =
            settings.gtk_interface_color_scheme() == InterfaceColorScheme::Dark;
        let portal_proxy = gio::DBusProxy::for_bus_sync(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES | gio::DBusProxyFlags::DO_NOT_AUTO_START,
            None,
            PORTAL_BUS_NAME,
            PORTAL_OBJECT_PATH,
            PORTAL_SETTINGS_IFACE,
            None::<&gio::Cancellable>,
        )
        .ok();

        let provider = CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                STYLE_PROVIDER_PRIORITY_USER,
            );
        }

        let scheme_presets = discover_scheme_presets();
        let themes = load_user_themes(&themes_dir);
        let active_theme_id = if themes
            .iter()
            .chain(scheme_presets.iter())
            .any(|t| t.id == prefs.theme_id)
        {
            prefs.theme_id.clone()
        } else {
            DEFAULT_THEME_ID.to_string()
        };

        let mut manager = Self {
            settings,
            portal_proxy,
            fallback_system_dark,
            themes_dir,
            scheme_presets,
            themes,
            active_theme_id,
            mode: prefs.theme_mode,
            preview: None,
            provider,
            on_change: Vec::new(),
        };

        manager.apply();
        manager
    }

    /// Subscribes to live desktop color-scheme changes via `org.freedesktop.portal.Settings`
    /// (`SettingChanged`) when in `ThemeMode::System`.
    pub fn install_system_listener(theme: &Rc<RefCell<Self>>) {
        let portal_proxy = theme.borrow().portal_proxy.clone();
        if let Some(proxy) = portal_proxy {
            let theme_ref = theme.clone();
            proxy.connect_local("g-signal", false, move |values| {
                let signal_name = values.get(2).and_then(|v| v.get::<&str>().ok());
                if signal_name != Some("SettingChanged") {
                    return None;
                }
                let params = values
                    .get(3)
                    .and_then(|v| v.get::<gtk::glib::Variant>().ok())?;
                if params.n_children() >= 2
                    && let (Some(ns), Some(key)) = (
                        params.child_value(0).get::<String>(),
                        params.child_value(1).get::<String>(),
                    )
                    && ns == "org.freedesktop.appearance"
                    && key == "color-scheme"
                    && let Ok(mut mgr) = theme_ref.try_borrow_mut()
                    && mgr.mode == ThemeMode::System
                {
                    mgr.apply();
                }
                None
            });
        }
    }

    pub fn mode(&self) -> ThemeMode {
        self.mode
    }

    pub fn active_theme_id(&self) -> &str {
        &self.active_theme_id
    }

    pub fn theme_by_id(&self, id: &str) -> Option<&CustomTheme> {
        self.themes
            .iter()
            .chain(self.scheme_presets.iter())
            .find(|t| t.id == id)
    }

    pub fn is_dark(&self) -> bool {
        self.resolve().0
    }

    pub fn snapshot(&self) -> ThemeSnapshot {
        let (is_dark, palette, single_variant_active) = self.resolve();
        ThemeSnapshot {
            mode: self.mode,
            active_theme_id: self.active_theme_id.clone(),
            scheme_presets: self.scheme_presets.clone(),
            themes: self.themes.clone(),
            is_dark,
            single_variant_active,
            editor_scheme: resolve_editor_scheme(is_dark, palette),
            palette: palette.cloned(),
        }
    }

    pub fn set_mode(&mut self, mode: ThemeMode) {
        self.mode = mode;
        self.apply();
    }

    pub fn set_active_theme(&mut self, id: &str) -> String {
        self.preview = None;
        self.active_theme_id = if id != DEFAULT_THEME_ID
            && self
                .themes
                .iter()
                .chain(self.scheme_presets.iter())
                .any(|t| t.id == id)
        {
            id.to_string()
        } else {
            DEFAULT_THEME_ID.to_string()
        };
        self.apply();
        self.active_theme_id.clone()
    }

    pub fn upsert_theme(&mut self, mut theme: CustomTheme, activate: bool) -> Result<(), String> {
        theme.validate_and_normalize()?;
        save_user_theme(&self.themes_dir, &theme)?;
        self.themes = load_user_themes(&self.themes_dir);
        if activate {
            self.active_theme_id = theme.id;
        }
        self.preview = None;
        self.apply();
        Ok(())
    }

    pub fn duplicate_theme(&mut self, source_id: Option<&str>) -> CustomTheme {
        if let Some(src) = source_id.and_then(|id| self.theme_by_id(id)) {
            let mut copy = src.clone();
            copy.id = generate_theme_id();
            copy.name = format!("{} Copy", src.name);
            copy
        } else {
            CustomTheme::new_both(generate_theme_id(), "Custom Theme")
        }
    }

    pub fn delete_theme(&mut self, id: &str) -> Result<(), String> {
        delete_user_theme(&self.themes_dir, id)?;
        self.themes = load_user_themes(&self.themes_dir);
        if self.active_theme_id == id {
            self.active_theme_id = DEFAULT_THEME_ID.to_string();
        }
        if let Some((draft, _)) = &self.preview
            && draft.id == id
        {
            self.preview = None;
        }
        self.apply();
        Ok(())
    }

    pub fn import_theme_from_str(
        &mut self,
        raw: &str,
        activate: bool,
    ) -> Result<CustomTheme, String> {
        let mut parsed = CustomTheme::from_toml_str(raw)?;
        if parsed.id == DEFAULT_THEME_ID
            || parsed.id.starts_with(SCHEME_THEME_PREFIX)
            || self.themes.iter().any(|t| t.id == parsed.id)
        {
            parsed.id = generate_theme_id();
        }
        self.upsert_theme(parsed.clone(), activate)?;
        Ok(parsed)
    }

    pub fn set_preview(&mut self, preview: Option<(CustomTheme, Option<bool>)>) {
        self.preview = preview;
        self.apply();
    }

    fn mode_is_dark(&self) -> bool {
        match self.mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => self
                .portal_proxy
                .as_ref()
                .and_then(read_portal_color_scheme)
                .unwrap_or(self.fallback_system_dark),
        }
    }

    /// Single source of truth resolving active theme + `mode` -> `(is_dark, palette, single_variant_active)`.
    pub fn resolve(&self) -> (bool, Option<&ColorPalette>, bool) {
        let (theme_opt, force_dark) = if let Some((draft, forced)) = &self.preview {
            (Some(draft), *forced)
        } else if self.active_theme_id == DEFAULT_THEME_ID {
            (None, None)
        } else {
            (
                self.themes
                    .iter()
                    .chain(self.scheme_presets.iter())
                    .find(|t| t.id == self.active_theme_id),
                None,
            )
        };

        let mode_dark = force_dark.unwrap_or_else(|| self.mode_is_dark());
        match theme_opt {
            None => (mode_dark, None, false),
            Some(theme) if theme.variant_kind == ThemeVariantKind::Single => {
                (theme.single_dark, theme.single.as_ref(), true)
            }
            Some(theme) => (mode_dark, theme.palette_for(mode_dark), false),
        }
    }

    pub fn apply(&mut self) {
        let (is_dark, palette, single_variant_active) = self.resolve();
        // Keep Mind on Adwaita with explicit Light/Dark scheme so System, Light, and Dark stay
        // consistent regardless of desktop GTK theme (e.g. Breeze on KDE).
        self.settings.set_property("gtk-theme-name", "Adwaita");
        let gtk_scheme = if is_dark {
            InterfaceColorScheme::Dark
        } else {
            InterfaceColorScheme::Light
        };
        self.settings.set_gtk_interface_color_scheme(gtk_scheme);

        let editor_scheme = resolve_editor_scheme(is_dark, palette);
        let css = palette.map(generate_palette_css).unwrap_or_default();
        self.provider.load_from_string(&css);

        let snapshot = ThemeSnapshot {
            mode: self.mode,
            active_theme_id: self.active_theme_id.clone(),
            scheme_presets: self.scheme_presets.clone(),
            themes: self.themes.clone(),
            is_dark,
            single_variant_active,
            editor_scheme,
            palette: palette.cloned(),
        };
        for cb in &self.on_change {
            cb(&snapshot);
        }
    }

    pub fn connect_changed(&mut self, callback: impl Fn(&ThemeSnapshot) + 'static) {
        self.on_change.push(Rc::new(callback));
    }
}

fn read_portal_color_scheme(proxy: &gio::DBusProxy) -> Option<bool> {
    let reply = proxy
        .call_sync(
            "ReadOne",
            Some(&("org.freedesktop.appearance", "color-scheme").to_variant()),
            gio::DBusCallFlags::NONE,
            250,
            None::<&gio::Cancellable>,
        )
        .ok()?;
    let outer = reply.child_value(0);
    let value = outer.get::<u32>().or_else(|| {
        outer
            .get::<gtk::glib::Variant>()
            .and_then(|inner| inner.get::<u32>())
    })?;
    match value {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

fn resolve_editor_scheme(is_dark: bool, palette: Option<&ColorPalette>) -> String {
    let fallback = if is_dark { "Adwaita-dark" } else { "Adwaita" };
    let Some(requested) = palette.and_then(|p| p.editor_scheme.as_deref()) else {
        return fallback.to_string();
    };
    let manager = StyleSchemeManager::new();
    if manager.scheme(requested).is_some() {
        requested.to_string()
    } else {
        fallback.to_string()
    }
}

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
            "button:not(.flat):not(.suggested-action):not(.destructive-action):not(.dbms-tab):not(.minimize):not(.maximize):not(.close):not(:checked), \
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
            "button:not(.flat):not(.suggested-action):not(.destructive-action):not(.dbms-tab):not(.minimize):not(.maximize):not(.close):not(:checked):hover, \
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

        // Popovers & Dropdown popup menus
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

    css
}

#[cfg(test)]
mod tests {
    use super::*;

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
