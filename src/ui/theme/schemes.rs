use crate::ui::theme::colors::{
    ColorPalette, ColorVar, CustomTheme, ThemeVariantKind, is_dark_hex, normalize_hex_color,
};
use sourceview5::{StyleScheme, StyleSchemeManager};
use std::collections::HashSet;

pub const SCHEME_THEME_PREFIX: &str = "scheme-";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemeColorsInput {
    pub id: String,
    pub name: String,
    pub text_fg: Option<String>,
    pub text_bg: Option<String>,
    pub current_line_bg: Option<String>,
    pub accent_candidate: Option<String>,
}

/// Discovers GtkSourceView style schemes and pairs their Light & Dark variants into themes.
pub fn discover_scheme_presets() -> Vec<CustomTheme> {
    if !gtk::is_initialized() {
        return Vec::new();
    }

    let mgr = StyleSchemeManager::new();
    let mut ids: Vec<String> = mgr
        .scheme_ids()
        .into_iter()
        .map(|s| s.to_string())
        .collect();
    ids.sort();

    let mut visited = HashSet::new();
    let mut presets = Vec::new();

    for id in &ids {
        if visited.contains(id) {
            continue;
        }
        // Built-in Default already uses native Adwaita + Adwaita / Adwaita-dark syntax schemes.
        if id.eq_ignore_ascii_case("adwaita") || id.eq_ignore_ascii_case("adwaita-dark") {
            visited.insert(id.clone());
            continue;
        }

        let Some(scheme) = mgr.scheme(id) else {
            continue;
        };
        let dark_partner = scheme
            .metadata("dark-variant")
            .map(|s| s.to_string())
            .filter(|p| p != id && mgr.scheme(p).is_some());
        let light_partner = scheme
            .metadata("light-variant")
            .map(|s| s.to_string())
            .filter(|p| p != id && mgr.scheme(p).is_some());

        let (light_scheme, dark_scheme) = if let Some(dark_id) = dark_partner {
            visited.insert(id.clone());
            visited.insert(dark_id.clone());
            (Some(scheme), mgr.scheme(&dark_id))
        } else if let Some(light_id) = light_partner {
            visited.insert(id.clone());
            visited.insert(light_id.clone());
            (mgr.scheme(&light_id), Some(scheme))
        } else {
            visited.insert(id.clone());
            let input = extract_scheme_input(&scheme);
            let is_dark = input
                .text_bg
                .as_deref()
                .and_then(is_dark_hex)
                .unwrap_or(false);
            let mut single = CustomTheme {
                id: format!("{SCHEME_THEME_PREFIX}{id}"),
                name: input.name.clone(),
                variant_kind: ThemeVariantKind::Single,
                single_dark: is_dark,
                single: Some(derive_palette_from_input(&input, is_dark)),
                light: None,
                dark: None,
            };
            if single.validate_and_normalize().is_ok() {
                presets.push(single);
            }
            continue;
        };

        if let (Some(light_s), Some(dark_s)) = (light_scheme, dark_scheme) {
            let light_in = extract_scheme_input(&light_s);
            let dark_in = extract_scheme_input(&dark_s);
            let name = clean_pair_name(&light_in.name, &dark_in.name);
            let slug = clean_pair_id(&light_in.id, &dark_in.id);
            let mut dual = CustomTheme {
                id: format!("{SCHEME_THEME_PREFIX}{slug}"),
                name,
                variant_kind: ThemeVariantKind::Both,
                single_dark: false,
                single: None,
                light: Some(derive_palette_from_input(&light_in, false)),
                dark: Some(derive_palette_from_input(&dark_in, true)),
            };
            if dual.validate_and_normalize().is_ok() {
                presets.push(dual);
            }
        }
    }

    presets.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    presets
}

fn extract_scheme_input(scheme: &StyleScheme) -> SchemeColorsInput {
    let text_style = scheme.style("text");
    let text_fg = text_style
        .as_ref()
        .and_then(|s| s.foreground())
        .and_then(|c| normalize_hex_color(&c).ok());
    let text_bg = text_style
        .as_ref()
        .and_then(|s| s.background())
        .and_then(|c| normalize_hex_color(&c).ok());
    let current_line_bg = scheme
        .style("current-line")
        .and_then(|s| s.background())
        .and_then(|c| normalize_hex_color(&c).ok());

    let accent_candidate = ["def:type", "def:keyword", "def:string", "def:identifier"]
        .into_iter()
        .filter_map(|key| scheme.style(key).and_then(|s| s.foreground()))
        .find_map(|c| normalize_hex_color(&c).ok());

    SchemeColorsInput {
        id: scheme.id().to_string(),
        name: scheme.name().to_string(),
        text_fg,
        text_bg,
        current_line_bg,
        accent_candidate,
    }
}

pub fn derive_palette_from_input(input: &SchemeColorsInput, is_dark: bool) -> ColorPalette {
    let mut palette = ColorPalette {
        editor_scheme: Some(input.id.clone()),
        ..Default::default()
    };

    if let Some(bg) = input.text_bg.as_deref() {
        let _ = palette.set(ColorVar::ViewBg, Some(bg.to_string()));
        if is_dark {
            let win_bg = mix_hex(bg, "#ffffff", 0.04).unwrap_or_else(|| bg.to_string());
            let bar_bg = input
                .current_line_bg
                .clone()
                .unwrap_or_else(|| mix_hex(bg, "#ffffff", 0.09).unwrap_or_else(|| bg.to_string()));
            let side_bg = mix_hex(bg, "#ffffff", 0.06).unwrap_or_else(|| bg.to_string());
            let card_bg = mix_hex(bg, "#ffffff", 0.08).unwrap_or_else(|| bg.to_string());
            let _ = palette.set(ColorVar::WindowBg, Some(win_bg));
            let _ = palette.set(ColorVar::SidebarBg, Some(side_bg));
            let _ = palette.set(ColorVar::HeaderbarBg, Some(bar_bg));
            let _ = palette.set(ColorVar::CardBg, Some(card_bg));
        } else {
            let win_bg = mix_hex(bg, "#000000", 0.04).unwrap_or_else(|| bg.to_string());
            let bar_bg = input
                .current_line_bg
                .clone()
                .unwrap_or_else(|| mix_hex(bg, "#000000", 0.07).unwrap_or_else(|| bg.to_string()));
            let side_bg = mix_hex(bg, "#000000", 0.06).unwrap_or_else(|| bg.to_string());
            let card_bg = mix_hex(bg, "#ffffff", 0.25).unwrap_or_else(|| bg.to_string());
            let _ = palette.set(ColorVar::WindowBg, Some(win_bg));
            let _ = palette.set(ColorVar::SidebarBg, Some(side_bg));
            let _ = palette.set(ColorVar::HeaderbarBg, Some(bar_bg));
            let _ = palette.set(ColorVar::CardBg, Some(card_bg));
        }
    }

    if let Some(fg) = input.text_fg.as_deref() {
        let _ = palette.set(ColorVar::Fg, Some(fg.to_string()));
    }
    if let Some(accent) = input.accent_candidate.as_deref() {
        let _ = palette.set(ColorVar::Accent, Some(accent.to_string()));
    }

    palette
}

pub fn clean_pair_name(light_name: &str, dark_name: &str) -> String {
    let strip_suffix = |s: &str| {
        s.trim()
            .strip_suffix(" Light")
            .or_else(|| s.trim().strip_suffix(" Dark"))
            .unwrap_or(s.trim())
            .to_string()
    };
    let l_base = strip_suffix(light_name);
    let d_base = strip_suffix(dark_name);
    if l_base.eq_ignore_ascii_case(&d_base) {
        l_base
    } else {
        format!("{l_base} / {d_base}")
    }
}

fn clean_pair_id(light_id: &str, dark_id: &str) -> String {
    let base = light_id
        .strip_suffix("-light")
        .or_else(|| dark_id.strip_suffix("-dark"))
        .unwrap_or(light_id);
    base.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

fn parse_rgb_u8(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    Some((
        u8::from_str_radix(&h[0..2], 16).ok()?,
        u8::from_str_radix(&h[2..4], 16).ok()?,
        u8::from_str_radix(&h[4..6], 16).ok()?,
    ))
}

fn mix_hex(base: &str, tint: &str, weight: f64) -> Option<String> {
    let (r1, g1, b1) = parse_rgb_u8(base)?;
    let (r2, g2, b2) = parse_rgb_u8(tint)?;
    let t = weight.clamp(0.0, 1.0);
    let blend = |a: u8, b: u8| ((a as f64) * (1.0 - t) + (b as f64) * t).round() as u8;
    Some(format!(
        "#{:02x}{:02x}{:02x}",
        blend(r1, r2),
        blend(g1, g2),
        blend(b1, b2)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_paired_scheme_names_and_derives_palette_colors() {
        assert_eq!(
            clean_pair_name("Solarized Light", "Solarized Dark"),
            "Solarized"
        );
        assert_eq!(clean_pair_name("Cobalt Light", "Cobalt"), "Cobalt");
        assert_eq!(clean_pair_name("Kate", "Kate Dark"), "Kate");
        assert_eq!(clean_pair_name("Tango", "Oblivion"), "Tango / Oblivion");

        let solarized_dark = SchemeColorsInput {
            id: "solarized-dark".to_string(),
            name: "Solarized Dark".to_string(),
            text_fg: Some("#93a1a1".to_string()),
            text_bg: Some("#002b36".to_string()),
            current_line_bg: Some("#073642".to_string()),
            accent_candidate: Some("#b58900".to_string()),
        };
        let palette = derive_palette_from_input(&solarized_dark, true);
        assert_eq!(palette.editor_scheme.as_deref(), Some("solarized-dark"));
        assert_eq!(palette.view_bg.as_deref(), Some("#002b36"));
        assert_eq!(palette.headerbar_bg.as_deref(), Some("#073642"));
        assert_eq!(palette.fg.as_deref(), Some("#93a1a1"));
        assert_eq!(palette.accent.as_deref(), Some("#b58900"));
        assert!(palette.window_bg.is_some());
        assert!(palette.sidebar_bg.is_some());
    }
}
