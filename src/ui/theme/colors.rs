use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

impl FromStr for ThemeMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_str_opt(s).ok_or_else(|| format!("Unknown theme mode: {s}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorVar {
    Accent,
    WindowBg,
    ViewBg,
    SidebarBg,
    HeaderbarBg,
    CardBg,
    Fg,
    Success,
    Warning,
    Error,
}

impl ColorVar {
    pub const ALL: [Self; 10] = [
        Self::Accent,
        Self::WindowBg,
        Self::ViewBg,
        Self::SidebarBg,
        Self::HeaderbarBg,
        Self::CardBg,
        Self::Fg,
        Self::Success,
        Self::Warning,
        Self::Error,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Accent => "Accent",
            Self::WindowBg => "Window background",
            Self::ViewBg => "Editor & view background",
            Self::SidebarBg => "Sidebar background",
            Self::HeaderbarBg => "Header bar background",
            Self::CardBg => "Card & toolbar background",
            Self::Fg => "Text / foreground",
            Self::Success => "Success badge",
            Self::Warning => "Warning badge",
            Self::Error => "Error text",
        }
    }

    pub fn css_var(self) -> &'static str {
        match self {
            Self::Accent => "@accent_color",
            Self::WindowBg => "@window_bg_color",
            Self::ViewBg => "@view_bg_color",
            Self::SidebarBg => "@sidebar_bg_color",
            Self::HeaderbarBg => "@headerbar_bg_color",
            Self::CardBg => "@card_bg_color",
            Self::Fg => "@window_fg_color",
            Self::Success => "@mind_ok_color",
            Self::Warning => "@mind_warn_color",
            Self::Error => "@mind_error_color",
        }
    }

    pub fn default_hex(self, is_dark: bool) -> &'static str {
        match (self, is_dark) {
            (Self::Accent, false) => "#3584e4",
            (Self::Accent, true) => "#3584e4",
            (Self::WindowBg, false) => "#fafafa",
            (Self::WindowBg, true) => "#242424",
            (Self::ViewBg, false) => "#ffffff",
            (Self::ViewBg, true) => "#1e1e1e",
            (Self::SidebarBg, false) => "#ebebeb",
            (Self::SidebarBg, true) => "#2e2e2e",
            (Self::HeaderbarBg, false) => "#ebebeb",
            (Self::HeaderbarBg, true) => "#303030",
            (Self::CardBg, false) => "#ffffff",
            (Self::CardBg, true) => "#333333",
            (Self::Fg, false) => "#2e2e2e",
            (Self::Fg, true) => "#ffffff",
            (Self::Success, _) => "#26a269",
            (Self::Warning, _) => "#e66100",
            (Self::Error, _) => "#c01c28",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ColorPalette {
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub window_bg: Option<String>,
    #[serde(default)]
    pub view_bg: Option<String>,
    #[serde(default)]
    pub sidebar_bg: Option<String>,
    #[serde(default)]
    pub headerbar_bg: Option<String>,
    #[serde(default)]
    pub card_bg: Option<String>,
    #[serde(default)]
    pub fg: Option<String>,
    #[serde(default)]
    pub success: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub editor_scheme: Option<String>,
}

impl ColorPalette {
    pub fn get(&self, var: ColorVar) -> Option<&str> {
        match var {
            ColorVar::Accent => self.accent.as_deref(),
            ColorVar::WindowBg => self.window_bg.as_deref(),
            ColorVar::ViewBg => self.view_bg.as_deref(),
            ColorVar::SidebarBg => self.sidebar_bg.as_deref(),
            ColorVar::HeaderbarBg => self.headerbar_bg.as_deref(),
            ColorVar::CardBg => self.card_bg.as_deref(),
            ColorVar::Fg => self.fg.as_deref(),
            ColorVar::Success => self.success.as_deref(),
            ColorVar::Warning => self.warning.as_deref(),
            ColorVar::Error => self.error.as_deref(),
        }
    }

    pub fn set(&mut self, var: ColorVar, value: Option<String>) -> Result<(), String> {
        let normalized = match value {
            Some(raw) => Some(normalize_hex_color(&raw)?),
            None => None,
        };
        let slot = match var {
            ColorVar::Accent => &mut self.accent,
            ColorVar::WindowBg => &mut self.window_bg,
            ColorVar::ViewBg => &mut self.view_bg,
            ColorVar::SidebarBg => &mut self.sidebar_bg,
            ColorVar::HeaderbarBg => &mut self.headerbar_bg,
            ColorVar::CardBg => &mut self.card_bg,
            ColorVar::Fg => &mut self.fg,
            ColorVar::Success => &mut self.success,
            ColorVar::Warning => &mut self.warning,
            ColorVar::Error => &mut self.error,
        };
        *slot = normalized;
        Ok(())
    }

    pub fn validate_and_normalize(&mut self) -> Result<(), String> {
        for var in ColorVar::ALL {
            if let Some(raw) = self.get(var).map(str::to_string) {
                self.set(var, Some(raw))?;
            }
        }
        self.editor_scheme = self
            .editor_scheme
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Ok(())
    }

    pub fn is_css_empty(&self) -> bool {
        ColorVar::ALL.iter().all(|&var| self.get(var).is_none())
    }
}

pub use super::contrast::{contrast_warnings, is_dark_hex, normalize_hex_color, parse_rgb};
pub use super::custom::{
    CustomTheme, ThemeVariantKind, delete_user_theme, generate_theme_id, load_user_themes,
    save_user_theme,
};

#[cfg(test)]
#[path = "colors_tests.rs"]
mod tests;
