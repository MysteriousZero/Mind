pub mod colors;
pub mod schemes;

pub use colors::{
    ColorPalette, ColorVar, CustomTheme, ThemeMode, ThemeVariantKind, contrast_warnings,
    generate_theme_id, load_user_themes,
};
pub use schemes::discover_scheme_presets;

use crate::app::preferences::{AppPreferences, DEFAULT_THEME_ID};
use gtk::gio;
use gtk::prelude::*;
use gtk::{CssProvider, InterfaceColorScheme, STYLE_PROVIDER_PRIORITY_USER, Settings, gdk};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

pub mod contrast;
pub mod css;
pub mod css_rules;
pub mod custom;
mod manager_ops;

pub use css::generate_palette_css;
use manager_ops::{connect_portal_proxy, read_portal_color_scheme, resolve_editor_scheme};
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
        let portal_proxy = connect_portal_proxy();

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
