mod extract;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

pub use extract::extract_statement_parameters_for;

use crate::db::query::CellValue;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamKind {
    Anonymous,
    Numbered(usize),
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlParamSpec {
    /// 1-based SQLite parameter index within the statement.
    pub index: usize,
    pub kind: ParamKind,
    /// Human-readable display label (e.g. `:user_id`, `?1`, `? (#1)`).
    pub label: String,
    /// Key used to deduplicate shared parameters and remember previous values.
    pub cache_key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParamTypeMode {
    #[default]
    Auto,
    Text,
    Integer,
    Real,
    Null,
}

impl ParamTypeMode {
    pub const ALL_LABELS: [&'static str; 5] = ["Auto", "Text", "Integer", "Real", "NULL"];

    pub fn from_index(idx: u32) -> Self {
        match idx {
            1 => Self::Text,
            2 => Self::Integer,
            3 => Self::Real,
            4 => Self::Null,
            _ => Self::Auto,
        }
    }

    pub fn to_index(self) -> u32 {
        match self {
            Self::Auto => 0,
            Self::Text => 1,
            Self::Integer => 2,
            Self::Real => 3,
            Self::Null => 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedParamValue {
    pub text: String,
    pub mode: ParamTypeMode,
}

pub(super) fn find_dollar_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let len = bytes.len();
    if start + 1 >= len || bytes[start] != b'$' {
        return None;
    }
    let mut i = start + 1;
    if bytes[i] == b'$' {
        return Some(i);
    }
    if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        return None;
    }
    i += 1;
    while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    if i < len && bytes[i] == b'$' {
        Some(i)
    } else {
        None
    }
}

pub(super) fn is_sqlite_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

pub fn parse_bind_value(
    raw: &str,
    mode: ParamTypeMode,
    param_label: &str,
) -> Result<CellValue, String> {
    match mode {
        ParamTypeMode::Null => Ok(CellValue::Null),
        ParamTypeMode::Text => Ok(CellValue::Text(raw.to_string())),
        ParamTypeMode::Integer => raw
            .trim()
            .parse::<i64>()
            .map(CellValue::Integer)
            .map_err(|_| format!("Parameter {param_label}: '{raw}' is not a valid integer.")),
        ParamTypeMode::Real => raw
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(CellValue::Float)
            .ok_or_else(|| format!("Parameter {param_label}: '{raw}' is not a valid real number.")),
        ParamTypeMode::Auto => {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let unsigned = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
                let has_leading_zero =
                    unsigned.len() > 1 && unsigned.starts_with('0') && !unsigned.starts_with("0.");
                if !has_leading_zero {
                    if let Ok(i) = trimmed.parse::<i64>() {
                        return Ok(CellValue::Integer(i));
                    }
                    if let Some(f) = trimmed.parse::<f64>().ok().filter(|v| v.is_finite()) {
                        return Ok(CellValue::Float(f));
                    }
                }
            }
            Ok(CellValue::Text(raw.to_string()))
        }
    }
}

/// Converts `(one_based_index, value)` pairs into a dense parameter list starting at index 1,
/// filling any skipped indices (e.g. `?2` without `?1`) with `CellValue::Null`.
pub fn dense_param_values(indexed: &[(usize, CellValue)]) -> Vec<CellValue> {
    let max_idx = indexed.iter().map(|(idx, _)| *idx).max().unwrap_or(0);
    if max_idx == 0 {
        return Vec::new();
    }
    let mut dense = vec![CellValue::Null; max_idx];
    for (idx, value) in indexed {
        if *idx >= 1 && *idx <= max_idx {
            dense[*idx - 1] = value.clone();
        }
    }
    dense
}
