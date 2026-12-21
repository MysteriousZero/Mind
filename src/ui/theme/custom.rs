use super::colors::ColorPalette;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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
