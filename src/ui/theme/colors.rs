use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeVariantKind {
    #[default]
    Both,
    Single,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub variant_kind: ThemeVariantKind,
    /// Base GTK/widget appearance (`true` = Dark, `false` = Light) used when `variant_kind == Single`.
    #[serde(default)]
    pub single_dark: bool,
    #[serde(default)]
    pub single: Option<ColorPalette>,
    #[serde(default)]
    pub light: Option<ColorPalette>,
    #[serde(default)]
    pub dark: Option<ColorPalette>,
}

static THEME_ID_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn generate_theme_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = THEME_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("user-{millis}-{seq}")
}

impl CustomTheme {
    pub fn new_both(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            variant_kind: ThemeVariantKind::Both,
            single_dark: false,
            single: None,
            light: Some(ColorPalette::default()),
            dark: Some(ColorPalette::default()),
        }
    }

    #[cfg(test)]
    pub fn new_single(id: impl Into<String>, name: impl Into<String>, single_dark: bool) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            variant_kind: ThemeVariantKind::Single,
            single_dark,
            single: Some(ColorPalette::default()),
            light: None,
            dark: None,
        }
    }

    pub fn palette_for(&self, is_dark: bool) -> Option<&ColorPalette> {
        match self.variant_kind {
            ThemeVariantKind::Single => self.single.as_ref(),
            ThemeVariantKind::Both => {
                if is_dark {
                    self.dark.as_ref()
                } else {
                    self.light.as_ref()
                }
            }
        }
    }

    pub fn preview_palette(&self, dark_tab: bool) -> &ColorPalette {
        static EMPTY: ColorPalette = ColorPalette {
            accent: None,
            window_bg: None,
            view_bg: None,
            sidebar_bg: None,
            headerbar_bg: None,
            card_bg: None,
            fg: None,
            success: None,
            warning: None,
            error: None,
            editor_scheme: None,
        };
        self.palette_for(dark_tab).unwrap_or(&EMPTY)
    }

    pub fn editing_palette_mut(&mut self, dark_tab: bool) -> &mut ColorPalette {
        match self.variant_kind {
            ThemeVariantKind::Single => self.single.get_or_insert_with(ColorPalette::default),
            ThemeVariantKind::Both => {
                if dark_tab {
                    self.dark.get_or_insert_with(ColorPalette::default)
                } else {
                    self.light.get_or_insert_with(ColorPalette::default)
                }
            }
        }
    }

    pub fn validate_and_normalize(&mut self) -> Result<(), String> {
        self.id = self.id.trim().to_string();
        if self.id.is_empty() || self.id.eq_ignore_ascii_case("default") {
            return Err("Theme id cannot be empty or 'default'.".to_string());
        }
        if !self
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(format!(
                "Theme id '{}' contains invalid characters.",
                self.id
            ));
        }
        self.name = self.name.trim().to_string();
        if self.name.is_empty() {
            return Err("Theme name cannot be empty.".to_string());
        }
        if let Some(p) = &mut self.single {
            p.validate_and_normalize()?;
        }
        if let Some(p) = &mut self.light {
            p.validate_and_normalize()?;
        }
        if let Some(p) = &mut self.dark {
            p.validate_and_normalize()?;
        }
        Ok(())
    }

    pub fn from_toml_str(contents: &str) -> Result<Self, String> {
        let mut parsed: Self =
            toml::from_str(contents).map_err(|err| format!("Malformed theme TOML: {err}"))?;
        parsed.validate_and_normalize()?;
        Ok(parsed)
    }

    pub fn to_toml_string(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|err| format!("Failed to serialize theme: {err}"))
    }
}

pub fn load_user_themes(dir: &Path) -> Vec<CustomTheme> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut seen_ids = HashSet::new();
    let mut themes = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let Ok(contents) = fs::read_to_string(&path) else {
            eprintln!("Skipping unreadable theme file {}", path.display());
            continue;
        };
        match CustomTheme::from_toml_str(&contents) {
            Ok(theme) => {
                if seen_ids.insert(theme.id.clone()) {
                    themes.push(theme);
                } else {
                    eprintln!(
                        "Skipping duplicate theme id '{}' in {}",
                        theme.id,
                        path.display()
                    );
                }
            }
            Err(err) => {
                eprintln!("Ignoring invalid theme file {}: {err}", path.display());
            }
        }
    }
    themes.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    themes
}

pub fn save_user_theme(dir: &Path, theme: &CustomTheme) -> Result<PathBuf, String> {
    let mut normalized = theme.clone();
    normalized.validate_and_normalize()?;
    if normalized.id.starts_with("scheme-") {
        return Err("User theme id cannot use the reserved 'scheme-' prefix.".to_string());
    }
    fs::create_dir_all(dir)
        .map_err(|err| format!("Failed to create themes directory {}: {err}", dir.display()))?;
    let path = dir.join(format!("{}.toml", normalized.id));
    let body = normalized.to_toml_string()?;
    fs::write(&path, body).map_err(|err| format!("Failed to write {}: {err}", path.display()))?;
    Ok(path)
}

pub fn delete_user_theme(dir: &Path, id: &str) -> Result<(), String> {
    let path = dir.join(format!("{id}.toml"));
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|err| format!("Failed to remove {}: {err}", path.display()))?;
    }
    Ok(())
}

pub fn is_valid_hex_color(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some(hex) = trimmed.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn normalize_hex_color(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if !is_valid_hex_color(trimmed) {
        return Err(format!("Expected #rrggbb hex color, got '{raw}'"));
    }
    Ok(trimmed.to_ascii_lowercase())
}

pub fn parse_rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let hex = hex.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f64 / 255.0;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f64 / 255.0;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f64 / 255.0;
    Some((r, g, b))
}

fn relative_luminance(rgb: (f64, f64, f64)) -> f64 {
    let linearize = |c: f64| {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linearize(rgb.0) + 0.7152 * linearize(rgb.1) + 0.0722 * linearize(rgb.2)
}

pub fn is_dark_hex(hex: &str) -> Option<bool> {
    Some(relative_luminance(parse_rgb(hex)?) < 0.35)
}

pub fn contrast_ratio(hex_a: &str, hex_b: &str) -> Option<f64> {
    let lum_a = relative_luminance(parse_rgb(hex_a)?);
    let lum_b = relative_luminance(parse_rgb(hex_b)?);
    let (hi, lo) = if lum_a >= lum_b {
        (lum_a, lum_b)
    } else {
        (lum_b, lum_a)
    };
    Some((hi + 0.05) / (lo + 0.05))
}

pub fn contrast_warnings(palette: &ColorPalette, is_dark: bool) -> Vec<String> {
    let eff_fg = palette
        .fg
        .as_deref()
        .unwrap_or_else(|| ColorVar::Fg.default_hex(is_dark));
    let mut warnings = Vec::new();
    for bg_var in [
        ColorVar::WindowBg,
        ColorVar::ViewBg,
        ColorVar::SidebarBg,
        ColorVar::HeaderbarBg,
        ColorVar::CardBg,
    ] {
        if palette.fg.is_none() && palette.get(bg_var).is_none() {
            continue;
        }
        let eff_bg = palette
            .get(bg_var)
            .unwrap_or_else(|| bg_var.default_hex(is_dark));
        if let Some(ratio) = contrast_ratio(eff_fg, eff_bg)
            && ratio < 4.5
        {
            warnings.push(format!(
                "Low contrast ({ratio:.1}:1) between Text and {}",
                bg_var.label()
            ));
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_dual_and_single_variant_themes_with_normalized_hex() {
        let dual = r##"
id = "user-1"
name = "Ocean"
variant_kind = "both"

[light]
accent = "#1A73E8"
editor_scheme = "Adwaita"

[dark]
headerbar_bg = "#1E293B"
fg = "#F8FAFC"
"##;
        let parsed_dual = CustomTheme::from_toml_str(dual).expect("parse dual");
        assert_eq!(parsed_dual.variant_kind, ThemeVariantKind::Both);
        assert_eq!(
            parsed_dual
                .palette_for(false)
                .and_then(|p| p.accent.as_deref()),
            Some("#1a73e8")
        );
        assert_eq!(
            parsed_dual.palette_for(true).and_then(|p| p.fg.as_deref()),
            Some("#f8fafc")
        );
        assert_eq!(
            CustomTheme::from_toml_str(&parsed_dual.to_toml_string().expect("serialize dual"))
                .expect("reparse dual"),
            parsed_dual
        );

        let single = r##"
id = "user-2"
name = "Amber Fixed"
variant_kind = "single"
single_dark = true

[single]
accent = "#F59E0B"
window_bg = "#1C1917"
fg = "#FAFAF9"
"##;
        let parsed_single = CustomTheme::from_toml_str(single).expect("parse single");
        assert_eq!(parsed_single.variant_kind, ThemeVariantKind::Single);
        assert!(parsed_single.single_dark);
        assert_eq!(
            parsed_single.palette_for(false),
            parsed_single.palette_for(true)
        );
        assert_eq!(
            CustomTheme::from_toml_str(&parsed_single.to_toml_string().expect("serialize single"))
                .expect("reparse single"),
            parsed_single
        );
    }

    #[test]
    fn rejects_invalid_hex_and_skips_corrupt_theme_files() {
        for bad in ["#fff", "red", "#12345z", "123456", "#1234567", ""] {
            let raw = format!("id = \"user-x\"\nname = \"Bad\"\n[light]\naccent = \"{bad}\"\n");
            assert!(
                CustomTheme::from_toml_str(&raw).is_err(),
                "expected '{bad}' to be rejected"
            );
        }

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mind_themes_test_{nanos}"));
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join("broken.toml"), "broken = [ toml").expect("write broken");
        let valid = CustomTheme::new_single("user-ok", "Valid", true);
        save_user_theme(&dir, &valid).expect("save valid");

        let loaded = load_user_themes(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "user-ok");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn flags_low_contrast_between_text_and_backgrounds() {
        let mut palette = ColorPalette::default();
        palette
            .set(ColorVar::Fg, Some("#777777".to_string()))
            .expect("set fg");
        palette
            .set(ColorVar::WindowBg, Some("#888888".to_string()))
            .expect("set bg");
        let warnings = contrast_warnings(&palette, false);
        assert!(!warnings.is_empty());
        assert!(warnings[0].contains("Low contrast"));

        palette
            .set(ColorVar::Fg, Some("#111111".to_string()))
            .expect("good fg");
        palette
            .set(ColorVar::WindowBg, Some("#ffffff".to_string()))
            .expect("good bg");
        assert!(contrast_warnings(&palette, false).is_empty());
    }
}
