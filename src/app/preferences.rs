use crate::app::shortcuts::{SHORTCUT_SPECS, canonicalize_accel, default_shortcuts_map};
use crate::ui::theme::ThemeMode;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const DEFAULT_EDITOR_FONT_SIZE: u32 = 11;
pub const MIN_EDITOR_FONT_SIZE: u32 = 8;
pub const MAX_EDITOR_FONT_SIZE: u32 = 24;
pub const DEFAULT_ZOOM_PERCENT: u32 = 100;
pub const MIN_ZOOM_PERCENT: u32 = 70;
pub const MAX_ZOOM_PERCENT: u32 = 200;
pub const ZOOM_STEP_PERCENT: u32 = 10;
pub const ALLOWED_TAB_WIDTHS: [u32; 3] = [2, 4, 8];
pub const ALLOWED_PAGE_SIZES: [usize; 5] = [25, 50, 100, 250, 500];

pub const DEFAULT_THEME_ID: &str = "default";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPreferences {
    pub theme_mode: ThemeMode,
    pub theme_id: String,
    pub editor_font_size: u32,
    pub zoom_percent: u32,
    pub tab_width: u32,
    pub insert_spaces: bool,
    pub show_line_numbers: bool,
    pub highlight_current_line: bool,
    pub auto_indent: bool,
    pub show_editor_toolbar: bool,
    pub browse_page_size: usize,
    pub restore_last_workspace: bool,
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::System,
            theme_id: DEFAULT_THEME_ID.to_string(),
            editor_font_size: DEFAULT_EDITOR_FONT_SIZE,
            zoom_percent: DEFAULT_ZOOM_PERCENT,
            tab_width: 4,
            insert_spaces: true,
            show_line_numbers: true,
            highlight_current_line: true,
            auto_indent: true,
            show_editor_toolbar: true,
            browse_page_size: 100,
            restore_last_workspace: true,
            shortcuts: default_shortcuts_map(),
        }
    }
}

impl AppPreferences {
    pub(crate) fn resolve_config_dir_with<'a>(
        get_var: impl Fn(&str) -> Option<&'a str>,
    ) -> PathBuf {
        let non_empty = |name: &str| get_var(name).map(str::trim).filter(|s| !s.is_empty());

        let base = non_empty("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| non_empty("APPDATA").map(PathBuf::from))
            .or_else(|| non_empty("LOCALAPPDATA").map(PathBuf::from))
            .or_else(|| non_empty("HOME").map(|home| PathBuf::from(home).join(".config")))
            .or_else(|| {
                non_empty("USERPROFILE")
                    .map(|home| PathBuf::from(home).join("AppData").join("Roaming"))
            })
            .unwrap_or_else(|| PathBuf::from("."));

        base.join("mind")
    }

    pub fn config_dir() -> PathBuf {
        let xdg = std::env::var("XDG_CONFIG_HOME").ok();
        let app_data = std::env::var("APPDATA").ok();
        let local_app_data = std::env::var("LOCALAPPDATA").ok();
        let home = std::env::var("HOME").ok();
        let user_profile = std::env::var("USERPROFILE").ok();

        Self::resolve_config_dir_with(|name| match name {
            "XDG_CONFIG_HOME" => xdg.as_deref(),
            "APPDATA" => app_data.as_deref(),
            "LOCALAPPDATA" => local_app_data.as_deref(),
            "HOME" => home.as_deref(),
            "USERPROFILE" => user_profile.as_deref(),
            _ => None,
        })
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("settings.ini")
    }

    pub fn themes_dir() -> PathBuf {
        Self::config_dir().join("themes")
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::config_path())
    }

    pub fn load_from_path(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(content) => Self::parse_ini(&content),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to_path(&Self::config_path())
    }

    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, self.to_ini())
    }

    pub fn parse_ini(contents: &str) -> Self {
        let mut prefs = Self::default();
        for line in contents.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
                continue;
            }
            let Some((key, value)) = trimmed.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let val = value.trim();

            match key {
                "theme_mode" | "theme" => {
                    prefs.theme_mode = ThemeMode::from_str_opt(val).unwrap_or_default();
                }
                "theme_id" => {
                    let trimmed = val.trim();
                    prefs.theme_id = if trimmed.is_empty() {
                        DEFAULT_THEME_ID.to_string()
                    } else {
                        trimmed.to_string()
                    };
                }
                "editor_font_size" => {
                    if let Ok(size) = val.parse::<u32>() {
                        prefs.editor_font_size =
                            size.clamp(MIN_EDITOR_FONT_SIZE, MAX_EDITOR_FONT_SIZE);
                    }
                }
                "zoom_percent" => {
                    if let Ok(zoom) = val.parse::<u32>() {
                        prefs.zoom_percent = zoom.clamp(MIN_ZOOM_PERCENT, MAX_ZOOM_PERCENT);
                    }
                }
                "tab_width" => {
                    if let Ok(w) = val.parse::<u32>()
                        && ALLOWED_TAB_WIDTHS.contains(&w)
                    {
                        prefs.tab_width = w;
                    }
                }
                "insert_spaces" => {
                    if let Some(b) = parse_bool(val) {
                        prefs.insert_spaces = b;
                    }
                }
                "show_line_numbers" => {
                    if let Some(b) = parse_bool(val) {
                        prefs.show_line_numbers = b;
                    }
                }
                "highlight_current_line" => {
                    if let Some(b) = parse_bool(val) {
                        prefs.highlight_current_line = b;
                    }
                }
                "auto_indent" => {
                    if let Some(b) = parse_bool(val) {
                        prefs.auto_indent = b;
                    }
                }
                "show_editor_toolbar" => {
                    if let Some(b) = parse_bool(val) {
                        prefs.show_editor_toolbar = b;
                    }
                }
                "browse_page_size" => {
                    if let Ok(size) = val.parse::<usize>()
                        && ALLOWED_PAGE_SIZES.contains(&size)
                    {
                        prefs.browse_page_size = size;
                    }
                }
                "restore_last_workspace" => {
                    if let Some(b) = parse_bool(val) {
                        prefs.restore_last_workspace = b;
                    }
                }
                other if other.starts_with("shortcut.") => {
                    let id = &other["shortcut.".len()..];
                    if SHORTCUT_SPECS.iter().any(|s| s.id == id) {
                        let normalized = canonicalize_accel(val).unwrap_or_default();
                        prefs.shortcuts.insert(id.to_string(), normalized);
                    }
                }
                _ => {}
            }
        }
        prefs
    }

    pub fn shortcut_for(&self, id: &str) -> String {
        self.shortcuts
            .get(id)
            .cloned()
            .or_else(|| crate::app::shortcuts::spec_by_id(id).map(|s| s.default_accel.to_string()))
            .unwrap_or_default()
    }

    pub fn to_ini(&self) -> String {
        let mut out = format!(
            "theme_mode={}\n\
             theme_id={}\n\
             editor_font_size={}\n\
             zoom_percent={}\n\
             tab_width={}\n\
             insert_spaces={}\n\
             show_line_numbers={}\n\
             highlight_current_line={}\n\
             auto_indent={}\n\
             show_editor_toolbar={}\n\
             browse_page_size={}\n\
             restore_last_workspace={}\n",
            self.theme_mode.as_str(),
            self.theme_id,
            self.editor_font_size,
            self.zoom_percent,
            self.tab_width,
            self.insert_spaces,
            self.show_line_numbers,
            self.highlight_current_line,
            self.auto_indent,
            self.show_editor_toolbar,
            self.browse_page_size,
            self.restore_last_workspace,
        );
        for spec in SHORTCUT_SPECS {
            let accel = self.shortcut_for(spec.id);
            out.push_str(&format!("shortcut.{}={accel}\n", spec.id));
        }
        out
    }
}

fn parse_bool(val: &str) -> Option<bool> {
    match val.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_preferences_and_clamps_invalid_values() {
        let mut prefs = AppPreferences {
            theme_mode: ThemeMode::Dark,
            theme_id: "user-123".to_string(),
            editor_font_size: 14,
            zoom_percent: 120,
            tab_width: 2,
            insert_spaces: false,
            show_line_numbers: false,
            highlight_current_line: true,
            auto_indent: false,
            show_editor_toolbar: false,
            browse_page_size: 250,
            restore_last_workspace: false,
            shortcuts: default_shortcuts_map(),
        };
        prefs
            .shortcuts
            .insert("run-query".to_string(), "<Primary>r".to_string());

        let ini = prefs.to_ini();
        let parsed = AppPreferences::parse_ini(&ini);
        assert_eq!(parsed, prefs);

        let fallback = AppPreferences::parse_ini(
            "theme=light\neditor_font_size=99\ntab_width=7\nbrowse_page_size=999\n",
        );
        assert_eq!(fallback.theme_mode, ThemeMode::Light);
        assert_eq!(fallback.editor_font_size, MAX_EDITOR_FONT_SIZE);
        assert_eq!(fallback.tab_width, 4);
        assert_eq!(fallback.browse_page_size, 100);
    }

    #[test]
    fn resolves_config_dir_for_xdg_and_windows_envs() {
        let win = AppPreferences::resolve_config_dir_with(|name| match name {
            "APPDATA" => Some("C:\\Users\\Alice\\AppData\\Roaming"),
            _ => None,
        });
        assert_eq!(
            win,
            std::path::PathBuf::from("C:\\Users\\Alice\\AppData\\Roaming").join("mind")
        );
    }
}
