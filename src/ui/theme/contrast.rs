use super::colors::{ColorPalette, ColorVar};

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
