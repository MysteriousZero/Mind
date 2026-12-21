use super::shortcuts::{SHORTCUT_SPECS, ShortcutSpec};
use gtk::prelude::*;
use gtk::{Application, gdk};
use std::collections::BTreeMap;

pub fn canonicalize_accel(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut rest = trimmed;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut super_mod = false;

    while rest.starts_with('<') {
        let end = rest.find('>')?;
        let token = &rest[1..end];
        match token.to_ascii_lowercase().as_str() {
            "primary" | "control" | "ctrl" => ctrl = true,
            "alt" | "mod1" => alt = true,
            "shift" => shift = true,
            "super" | "mod4" | "meta" => super_mod = true,
            _ => return None,
        }
        rest = &rest[end + 1..];
    }

    let key_trimmed = rest.trim();
    if key_trimmed.is_empty() {
        return None;
    }

    let key_norm = normalize_key_name(key_trimmed);
    let mut out = String::new();
    if ctrl {
        out.push_str("<Primary>");
    }
    if shift {
        out.push_str("<Shift>");
    }
    if alt {
        out.push_str("<Alt>");
    }
    if super_mod {
        out.push_str("<Super>");
    }
    out.push_str(&key_norm);
    Some(out)
}

fn normalize_key_name(key: &str) -> String {
    if key.chars().count() == 1 {
        let ch = key.chars().next().unwrap();
        return ch.to_ascii_lowercase().to_string();
    }
    match key.to_ascii_lowercase().as_str() {
        "return" | "enter" | "kp_enter" => "Return".to_string(),
        "escape" | "esc" => "Escape".to_string(),
        "backspace" => "BackSpace".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "tab" | "iso_left_tab" => "Tab".to_string(),
        "space" => "space".to_string(),
        "comma" => "comma".to_string(),
        "period" => "period".to_string(),
        "slash" => "slash".to_string(),
        "backslash" => "backslash".to_string(),
        "minus" => "minus".to_string(),
        "plus" | "equal" => key.to_ascii_lowercase(),
        lower if lower.starts_with('f') && lower[1..].parse::<u8>().is_ok() => {
            format!("F{}", &lower[1..])
        }
        other => other.to_string(),
    }
}

pub fn format_accel_display(accel: &str) -> String {
    let Some(canon) = canonicalize_accel(accel) else {
        return "Unassigned".to_string();
    };

    let mut parts = Vec::new();
    let mut rest = canon.as_str();
    while rest.starts_with('<') {
        let Some(end) = rest.find('>') else {
            break;
        };
        let token = &rest[1..end];
        parts.push(match token {
            "Primary" => "Ctrl",
            "Shift" => "Shift",
            "Alt" => "Alt",
            "Super" => "Super",
            other => other,
        });
        rest = &rest[end + 1..];
    }

    let key_display = match rest {
        "Return" => "Enter".to_string(),
        "comma" => ",".to_string(),
        "period" => ".".to_string(),
        "slash" => "/".to_string(),
        "backslash" => "\\".to_string(),
        "minus" => "-".to_string(),
        "space" => "Space".to_string(),
        s if s.len() == 1 => s.to_ascii_uppercase(),
        other => other.to_string(),
    };
    parts.push(&key_display);
    parts.join("+")
}

/// Checks if `candidate_accel` conflicts with any shortcut other than `target_id`.
pub fn find_duplicate_shortcut(
    shortcuts: &BTreeMap<String, String>,
    target_id: &str,
    candidate_accel: &str,
) -> Option<&'static ShortcutSpec> {
    let candidate_norm = canonicalize_accel(candidate_accel)?;
    for spec in SHORTCUT_SPECS {
        if spec.id == target_id {
            continue;
        }
        let assigned = shortcuts
            .get(spec.id)
            .map(String::as_str)
            .unwrap_or(spec.default_accel);
        if let Some(existing_norm) = canonicalize_accel(assigned)
            && existing_norm == candidate_norm
        {
            return Some(spec);
        }
    }
    None
}

/// Applies all configured shortcuts to the GTK `Application`.
pub fn apply_to_application(application: &Application, shortcuts: &BTreeMap<String, String>) {
    for spec in SHORTCUT_SPECS {
        let accel = shortcuts
            .get(spec.id)
            .map(String::as_str)
            .unwrap_or(spec.default_accel)
            .trim();
        if accel.is_empty() {
            application.set_accels_for_action(spec.action, &[]);
        } else {
            application.set_accels_for_action(spec.action, &[accel]);
        }
    }
}

/// Builds a canonical GTK accelerator string from a key-press event, returning `None` for
/// standalone modifier keys or invalid combinations.
pub fn accel_from_key_event(key: gdk::Key, mods: gdk::ModifierType) -> Option<String> {
    if matches!(
        key,
        gdk::Key::Shift_L
            | gdk::Key::Shift_R
            | gdk::Key::Control_L
            | gdk::Key::Control_R
            | gdk::Key::Alt_L
            | gdk::Key::Alt_R
            | gdk::Key::Super_L
            | gdk::Key::Super_R
            | gdk::Key::Meta_L
            | gdk::Key::Meta_R
            | gdk::Key::Caps_Lock
            | gdk::Key::Num_Lock
    ) {
        return None;
    }

    let filtered = mods
        & (gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::SHIFT_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::SUPER_MASK);

    // Require either a modifier or a function key so single typing keys aren't hijacked.
    let key_name = key.name()?.to_string();
    let is_fn_key = key_name.starts_with('F')
        && key_name[1..]
            .parse::<u8>()
            .is_ok_and(|n| (1..=24).contains(&n));
    if filtered.is_empty() && !is_fn_key {
        return None;
    }

    let raw = gtk::accelerator_name(key, filtered);
    if raw.is_empty() {
        return None;
    }
    canonicalize_accel(raw.as_str()).or_else(|| Some(raw.to_string()))
}

pub fn event_matches_accel(accel: &str, key: gdk::Key, mods: gdk::ModifierType) -> bool {
    let trimmed = accel.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some((parsed_key, parsed_mods)) = gtk::accelerator_parse(trimmed) else {
        return false;
    };
    let active_mods = mods
        & (gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::SHIFT_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::SUPER_MASK);
    parsed_key == key && parsed_mods == active_mods
}

#[cfg(test)]
mod tests {
    use super::super::shortcuts::default_shortcuts_map;
    use super::{canonicalize_accel, find_duplicate_shortcut, format_accel_display};

    #[test]
    fn canonicalizes_and_formats_accelerators_consistently() {
        assert_eq!(
            canonicalize_accel("<Control><Shift>F"),
            Some("<Primary><Shift>f".to_string())
        );
        assert_eq!(
            canonicalize_accel("<Shift><Primary>return"),
            Some("<Primary><Shift>Return".to_string())
        );
        assert_eq!(
            format_accel_display("<Primary><Shift>Return"),
            "Ctrl+Shift+Enter"
        );
        assert_eq!(format_accel_display("<Primary>comma"), "Ctrl+,");
        assert_eq!(format_accel_display(""), "Unassigned");
    }

    #[test]
    fn detects_duplicate_shortcuts_across_equivalent_modifiers() {
        let defaults = default_shortcuts_map();
        let conflict = find_duplicate_shortcut(&defaults, "format-sql", "<Control>S");
        assert_eq!(conflict.map(|s| s.id), Some("save-query"));

        // Re-assigning the same shortcut to its own current binding is not a duplicate.
        assert!(find_duplicate_shortcut(&defaults, "save-query", "<Primary>s").is_none());

        // Free combination is accepted.
        assert!(find_duplicate_shortcut(&defaults, "format-sql", "<Primary><Alt>f").is_none());
    }
}
