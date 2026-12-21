use crate::ui::theme::colors::{self, ColorPalette};
use std::sync::{LazyLock, RwLock};

static ACTIVE_PALETTE: LazyLock<RwLock<Palette>> =
    LazyLock::new(|| RwLock::new(default_palette(false)));

/// Updates the active ERD rendering palette from the dark flag and optional custom colors.
pub fn set_theme(is_dark: bool, custom: Option<&ColorPalette>) {
    let palette = build_palette(is_dark, custom);
    if let Ok(mut guard) = ACTIVE_PALETTE.write() {
        *guard = palette;
    }
}

#[allow(dead_code)]
pub fn set_dark_theme(is_dark: bool) {
    set_theme(is_dark, None);
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub bg: (f64, f64, f64),
    pub dot: (f64, f64, f64, f64),
    pub card_bg: (f64, f64, f64),
    pub header_bg: (f64, f64, f64),
    pub card_border: (f64, f64, f64, f64),
    pub shadow: (f64, f64, f64, f64),
    pub accent: (f64, f64, f64),
    pub text: (f64, f64, f64),
    pub text_muted: (f64, f64, f64),
    pub edge: (f64, f64, f64, f64),
    pub pk_bg: (f64, f64, f64, f64),
    pub pk_fg: (f64, f64, f64),
    pub fk_bg: (f64, f64, f64, f64),
    pub fk_fg: (f64, f64, f64),
    pub enum_bg: (f64, f64, f64, f64),
    pub enum_fg: (f64, f64, f64),
    pub enum_header_bg: (f64, f64, f64),
    pub enum_edge: (f64, f64, f64, f64),
    pub row_hover: (f64, f64, f64, f64),
}

fn default_palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: (0.11, 0.12, 0.14),
            dot: (1.0, 1.0, 1.0, 0.08),
            card_bg: (0.16, 0.17, 0.20),
            header_bg: (0.20, 0.22, 0.26),
            card_border: (1.0, 1.0, 1.0, 0.14),
            shadow: (0.0, 0.0, 0.0, 0.32),
            accent: (0.38, 0.63, 0.92),
            text: (0.93, 0.94, 0.96),
            text_muted: (0.63, 0.66, 0.72),
            edge: (0.60, 0.64, 0.72, 0.55),
            pk_bg: (0.90, 0.65, 0.10, 0.20),
            pk_fg: (0.97, 0.76, 0.28),
            fk_bg: (0.21, 0.52, 0.89, 0.22),
            fk_fg: (0.47, 0.73, 0.98),
            enum_bg: (0.62, 0.43, 0.95, 0.20),
            enum_fg: (0.78, 0.64, 0.98),
            enum_header_bg: (0.23, 0.20, 0.29),
            enum_edge: (0.68, 0.52, 0.94, 0.45),
            row_hover: (1.0, 1.0, 1.0, 0.04),
        }
    } else {
        Palette {
            bg: (0.97, 0.97, 0.98),
            dot: (0.0, 0.0, 0.0, 0.10),
            card_bg: (1.0, 1.0, 1.0),
            header_bg: (0.94, 0.95, 0.97),
            card_border: (0.0, 0.0, 0.0, 0.15),
            shadow: (0.0, 0.0, 0.0, 0.08),
            accent: (0.21, 0.52, 0.89),
            text: (0.13, 0.14, 0.16),
            text_muted: (0.45, 0.48, 0.54),
            edge: (0.35, 0.39, 0.46, 0.55),
            pk_bg: (0.85, 0.55, 0.0, 0.14),
            pk_fg: (0.68, 0.42, 0.0),
            fk_bg: (0.21, 0.52, 0.89, 0.14),
            fk_fg: (0.11, 0.40, 0.75),
            enum_bg: (0.50, 0.28, 0.85, 0.13),
            enum_fg: (0.42, 0.20, 0.75),
            enum_header_bg: (0.94, 0.92, 0.98),
            enum_edge: (0.50, 0.28, 0.85, 0.40),
            row_hover: (0.0, 0.0, 0.0, 0.03),
        }
    }
}

fn mix_rgb(a: (f64, f64, f64), b: (f64, f64, f64), t: f64) -> (f64, f64, f64) {
    let t = t.clamp(0.0, 1.0);
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn parse_opt_rgb(hex: Option<&String>) -> Option<(f64, f64, f64)> {
    hex.and_then(|s| colors::parse_rgb(s))
}

fn build_palette(dark: bool, custom: Option<&ColorPalette>) -> Palette {
    let mut pal = default_palette(dark);
    let Some(custom) = custom else {
        return pal;
    };

    let view_bg = parse_opt_rgb(custom.view_bg.as_ref());
    let window_bg = parse_opt_rgb(custom.window_bg.as_ref());
    let card_bg = parse_opt_rgb(custom.card_bg.as_ref());
    let headerbar_bg = parse_opt_rgb(custom.headerbar_bg.as_ref());
    let fg = parse_opt_rgb(custom.fg.as_ref());
    let accent = parse_opt_rgb(custom.accent.as_ref());
    let warning = parse_opt_rgb(custom.warning.as_ref());

    if let Some(bg) = view_bg.or(window_bg) {
        pal.bg = bg;
    }
    if let Some(c) = card_bg {
        pal.card_bg = c;
    } else if view_bg.is_some() || window_bg.is_some() {
        pal.card_bg = if dark {
            mix_rgb(pal.bg, (1.0, 1.0, 1.0), 0.08)
        } else {
            mix_rgb(pal.bg, (1.0, 1.0, 1.0), 0.25)
        };
    }

    if let Some(fg) = fg {
        pal.text = fg;
    }
    if fg.is_some() || card_bg.is_some() || view_bg.is_some() || window_bg.is_some() {
        pal.text_muted = mix_rgb(pal.text, pal.card_bg, 0.42);
        pal.dot = (
            pal.text.0,
            pal.text.1,
            pal.text.2,
            if dark { 0.08 } else { 0.10 },
        );
        pal.card_border = (pal.text.0, pal.text.1, pal.text.2, 0.16);
        pal.row_hover = (
            pal.text.0,
            pal.text.1,
            pal.text.2,
            if dark { 0.04 } else { 0.03 },
        );
        let edge_rgb = mix_rgb(pal.text, pal.bg, 0.35);
        pal.edge = (edge_rgb.0, edge_rgb.1, edge_rgb.2, 0.60);
    }

    if let Some(hdr) = headerbar_bg {
        pal.header_bg = hdr;
        pal.enum_header_bg = mix_rgb(hdr, pal.enum_fg, 0.14);
    } else if card_bg.is_some() || view_bg.is_some() || window_bg.is_some() {
        pal.header_bg = mix_rgb(pal.card_bg, pal.text, 0.07);
        pal.enum_header_bg = mix_rgb(pal.header_bg, pal.enum_fg, 0.14);
    }

    if let Some(acc) = accent {
        pal.accent = acc;
        pal.fk_fg = acc;
        pal.fk_bg = (acc.0, acc.1, acc.2, if dark { 0.20 } else { 0.14 });
    }
    if let Some(warn) = warning {
        pal.pk_fg = warn;
        pal.pk_bg = (warn.0, warn.1, warn.2, if dark { 0.20 } else { 0.14 });
    }

    pal
}

pub(super) fn current_palette() -> Palette {
    ACTIVE_PALETTE
        .read()
        .map(|g| *g)
        .unwrap_or_else(|_| default_palette(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::colors::ColorVar;

    #[test]
    fn builds_palette_from_custom_colors_and_falls_back_cleanly() {
        let light_default = build_palette(false, None);
        let dark_default = build_palette(true, None);
        assert!(light_default.bg.0 > 0.9 && dark_default.bg.0 < 0.2);

        let mut custom = ColorPalette::default();
        custom
            .set(ColorVar::ViewBg, Some("#102030".to_string()))
            .unwrap();
        custom
            .set(ColorVar::CardBg, Some("#182838".to_string()))
            .unwrap();
        custom
            .set(ColorVar::HeaderbarBg, Some("#203040".to_string()))
            .unwrap();
        custom
            .set(ColorVar::Fg, Some("#e0f0ff".to_string()))
            .unwrap();
        custom
            .set(ColorVar::Accent, Some("#ff8800".to_string()))
            .unwrap();

        let themed = build_palette(true, Some(&custom));
        assert!((themed.bg.0 - 16.0 / 255.0).abs() < 1e-6);
        assert!((themed.card_bg.1 - 40.0 / 255.0).abs() < 1e-6);
        assert!((themed.header_bg.2 - 64.0 / 255.0).abs() < 1e-6);
        assert!((themed.text.0 - 224.0 / 255.0).abs() < 1e-6);
        assert!((themed.accent.0 - 1.0).abs() < 1e-6);
        assert_eq!(themed.fk_fg, themed.accent);
    }
}
