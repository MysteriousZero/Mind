use super::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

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
