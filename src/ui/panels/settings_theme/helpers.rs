use crate::app::preferences::AppPreferences;
use crate::ui::components::icon;
use crate::ui::theme::{ColorVar, CustomTheme, ThemeSnapshot, ThemeVariantKind};
use gtk::gio;
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, FileDialog, FileFilter, Label, Orientation, gdk};
use std::rc::Rc;

pub(super) fn button_content(icon_name: &str, text: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 6);
    row.set_valign(Align::Center);
    row.append(&icon::sized_image(icon_name, 14));
    row.append(&Label::new(Some(text)));
    row
}

pub(super) fn setting_label(text: &str) -> Label {
    let title = Label::new(Some(text));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_valign(Align::Center);
    title
}

pub(super) fn rgba_to_hex(rgba: &gdk::RGBA) -> String {
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        to_u8(rgba.red()),
        to_u8(rgba.green()),
        to_u8(rgba.blue())
    )
}

pub(super) fn parse_rgba(hex: &str) -> gdk::RGBA {
    gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::BLACK)
}

pub(super) fn theme_file_dialog(title: &str, accept_label: &str) -> FileDialog {
    let dialog = FileDialog::new();
    dialog.set_title(title);
    dialog.set_accept_label(Some(accept_label));
    dialog.set_modal(true);

    let toml_filter = FileFilter::new();
    toml_filter.set_name(Some("Mind theme files (*.toml)"));
    toml_filter.add_pattern("*.toml");

    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&toml_filter);
    dialog.set_filters(Some(&filters));
    dialog.set_default_filter(Some(&toml_filter));
    dialog
}

pub(super) fn color_swatch_dot(hex: &str) -> GtkBox {
    let dot = GtkBox::new(Orientation::Horizontal, 0);
    dot.set_size_request(12, 12);
    dot.set_valign(Align::Center);
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&format!(
        "box {{ background-color: {hex}; border-radius: 6px; border: 1px solid alpha(currentColor, 0.25); }}"
    ));
    #[allow(deprecated)]
    dot.style_context()
        .add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    dot
}

pub(super) fn swatch_strip(theme: &CustomTheme) -> GtkBox {
    let strip = GtkBox::new(Orientation::Horizontal, 3);
    strip.set_valign(Align::Center);
    let (is_dark, palette) = match theme.variant_kind {
        ThemeVariantKind::Single => (theme.single_dark, theme.preview_palette(theme.single_dark)),
        ThemeVariantKind::Both => (false, theme.preview_palette(false)),
    };
    for var in [
        ColorVar::WindowBg,
        ColorVar::HeaderbarBg,
        ColorVar::Accent,
        ColorVar::Fg,
    ] {
        let hex = palette.get(var).unwrap_or_else(|| var.default_hex(is_dark));
        strip.append(&color_swatch_dot(hex));
    }
    strip
}

pub(super) fn slugify_filename(name: &str) -> String {
    let slug: String = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "custom-theme.toml".to_string()
    } else {
        format!("{trimmed}.toml")
    }
}

pub(super) type AppearanceSyncFn = Rc<dyn Fn(&AppPreferences, Option<&ThemeSnapshot>)>;
pub(super) type OpenBuilderFn = Rc<dyn Fn(CustomTheme, &str)>;
