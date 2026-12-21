use super::ThemeManager;
use super::colors::{
    ColorPalette, CustomTheme, delete_user_theme, generate_theme_id, load_user_themes,
    save_user_theme,
};
use super::schemes::SCHEME_THEME_PREFIX;
use crate::app::preferences::DEFAULT_THEME_ID;
use gtk::gio;
use gtk::prelude::*;
use sourceview5::StyleSchemeManager;

const PORTAL_BUS_NAME: &str = "org.freedesktop.portal.Desktop";
const PORTAL_OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_SETTINGS_IFACE: &str = "org.freedesktop.portal.Settings";

pub(super) fn connect_portal_proxy() -> Option<gio::DBusProxy> {
    gio::DBusProxy::for_bus_sync(
        gio::BusType::Session,
        gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES | gio::DBusProxyFlags::DO_NOT_AUTO_START,
        None,
        PORTAL_BUS_NAME,
        PORTAL_OBJECT_PATH,
        PORTAL_SETTINGS_IFACE,
        None::<&gio::Cancellable>,
    )
    .ok()
}

impl ThemeManager {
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
}

pub(super) fn read_portal_color_scheme(proxy: &gio::DBusProxy) -> Option<bool> {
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

pub(super) fn resolve_editor_scheme(is_dark: bool, palette: Option<&ColorPalette>) -> String {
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
