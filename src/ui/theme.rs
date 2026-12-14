use crate::app::preferences::AppPreferences;
use gtk::prelude::*;
use gtk::{InterfaceColorScheme, Settings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

pub struct ThemeManager {
    settings: Settings,
    mode: ThemeMode,
    system_is_dark: bool,
    is_dark: bool,
}

impl ThemeManager {
    pub fn new() -> Self {
        let settings = Settings::default().expect("No GTK settings available");

        // Capture the desktop appearance before applying our preference.
        let system_is_dark = settings.gtk_interface_color_scheme() == InterfaceColorScheme::Dark;

        let mode = Self::load_preference().unwrap_or(ThemeMode::System);

        let is_dark = match mode {
            ThemeMode::System => system_is_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };

        let manager = Self {
            settings,
            mode,
            system_is_dark,
            is_dark,
        };

        manager.apply_mode();

        manager
    }

    pub fn mode(&self) -> ThemeMode {
        self.mode
    }

    pub fn is_dark(&self) -> bool {
        self.is_dark
    }

    pub fn set_mode(&mut self, mode: ThemeMode) -> std::io::Result<()> {
        self.mode = mode;

        self.is_dark = match mode {
            ThemeMode::System => self.system_is_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };

        self.apply_mode();

        Self::save_preference(mode)
    }

    fn apply_mode(&self) {
        // Use Adwaita inside Mind instead of the desktop's Breeze theme.
        self.settings.set_property("gtk-theme-name", "Adwaita");

        let color_scheme = match self.mode {
            ThemeMode::System => {
                if self.system_is_dark {
                    InterfaceColorScheme::Dark
                } else {
                    InterfaceColorScheme::Light
                }
            }
            ThemeMode::Light => InterfaceColorScheme::Light,
            ThemeMode::Dark => InterfaceColorScheme::Dark,
        };

        self.settings.set_gtk_interface_color_scheme(color_scheme);
    }

    fn load_preference() -> Option<ThemeMode> {
        Some(AppPreferences::load().theme)
    }

    fn save_preference(mode: ThemeMode) -> std::io::Result<()> {
        let mut prefs = AppPreferences::load();
        prefs.theme = mode;
        prefs.save()
    }
}
