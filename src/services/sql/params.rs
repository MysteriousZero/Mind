use super::dialect::SqlDialect;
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

fn find_dollar_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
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

fn is_sqlite_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Scans a single SQL statement and returns unique bind parameter slots in order of appearance,
/// using SQLite's 1-based indexing rules while ignoring comments, string literals, and quoted identifiers.
#[cfg(test)]
pub fn extract_statement_parameters(sql: &str) -> Vec<SqlParamSpec> {
    extract_statement_parameters_for(SqlDialect::Sqlite, sql)
}

/// Dialect-aware parameter extraction (handles MySQL `#` comments, backslash escapes, and `@` variables).
pub fn extract_statement_parameters_for(dialect: SqlDialect, sql: &str) -> Vec<SqlParamSpec> {
    let bytes = sql.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut next_index = 1usize;
    let mut anonymous_ordinal = 0usize;
    let mut specs: Vec<SqlParamSpec> = Vec::new();
    let is_mysql = dialect == SqlDialect::MySql;

    while i < len {
        match bytes[i] {
            // MySQL `# ... \n` line comment
            b'#' if is_mysql => {
                i += 1;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            // Line comment: -- ... \n
            b'-' if i + 1 < len && bytes[i + 1] == b'-' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            // Block comment: /* ... */
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(len);
            }
            // Single/double/backtick quoted literals & identifiers
            quote @ (b'\'' | b'"' | b'`') => {
                let allow_backslash = is_mysql && quote != b'`';
                i += 1;
                while i < len {
                    if allow_backslash && bytes[i] == b'\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == quote {
                        i += 1;
                        if i < len && bytes[i] == quote {
                            i += 1;
                        } else {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            // Bracket-quoted identifier: [...]
            b'[' => {
                i += 1;
                while i < len && bytes[i] != b']' {
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            }
            // Anonymous `?` or numbered `?NNN`
            b'?' => {
                let start = i + 1;
                let mut end = start;
                while end < len && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if end > start {
                    if let Ok(explicit) = sql[start..end].parse::<usize>()
                        && explicit >= 1
                    {
                        if explicit >= next_index {
                            next_index = explicit + 1;
                        }
                        if !specs.iter().any(|s| s.index == explicit) {
                            let label = format!("?{explicit}");
                            specs.push(SqlParamSpec {
                                index: explicit,
                                kind: ParamKind::Numbered(explicit),
                                cache_key: label.clone(),
                                label,
                            });
                        }
                    }
                    i = end;
                } else {
                    let index = next_index;
                    next_index += 1;
                    anonymous_ordinal += 1;
                    specs.push(SqlParamSpec {
                        index,
                        kind: ParamKind::Anonymous,
                        label: format!("? (#{anonymous_ordinal})"),
                        cache_key: format!("pos:{index}"),
                    });
                    i += 1;
                }
            }
            // Dollar-quoted PostgreSQL string literals: $$...$$ or $tag$...$tag$
            b'$' => {
                if let Some(tag_end) = find_dollar_tag_end(bytes, i) {
                    let tag = &bytes[i..=tag_end];
                    i = tag_end + 1;
                    while i + tag.len() <= len {
                        if &bytes[i..i + tag.len()] == tag {
                            i += tag.len();
                            break;
                        }
                        i += 1;
                    }
                    continue;
                }

                let start = i + 1;
                let mut end = start;
                while end < len && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if end > start && (end == len || !is_sqlite_ident_byte(bytes[end])) {
                    if let Ok(explicit) = sql[start..end].parse::<usize>()
                        && explicit >= 1
                    {
                        if explicit >= next_index {
                            next_index = explicit + 1;
                        }
                        if !specs.iter().any(|s| s.index == explicit) {
                            let label = format!("${explicit}");
                            specs.push(SqlParamSpec {
                                index: explicit,
                                kind: ParamKind::Numbered(explicit),
                                cache_key: label.clone(),
                                label,
                            });
                        }
                    }
                    i = end;
                } else {
                    let mut end = i + 1;
                    while end < len {
                        if is_sqlite_ident_byte(bytes[end]) {
                            end += 1;
                        } else if end + 1 < len && bytes[end] == b':' && bytes[end + 1] == b':' {
                            end += 2;
                        } else {
                            break;
                        }
                    }
                    if end > i + 1 {
                        let token = &sql[i..end];
                        if !specs
                            .iter()
                            .any(|s| matches!(&s.kind, ParamKind::Named(name) if name == token))
                        {
                            let index = next_index;
                            next_index += 1;
                            specs.push(SqlParamSpec {
                                index,
                                kind: ParamKind::Named(token.to_string()),
                                label: token.to_string(),
                                cache_key: token.to_string(),
                            });
                        }
                        i = end;
                    } else {
                        i += 1;
                    }
                }
            }
            // Named `:name`, `@name` (skip MySQL `@user_var` / `@@sys_var` variables)
            b':' | b'@' => {
                if bytes[i] == b'@' && is_mysql {
                    i += 1;
                    if i < len && bytes[i] == b'@' {
                        i += 1;
                    }
                    while i < len && is_sqlite_ident_byte(bytes[i]) {
                        i += 1;
                    }
                    continue;
                }
                // Skip PostgreSQL `::type` casts.
                if bytes[i] == b':' && i + 1 < len && bytes[i + 1] == b':' {
                    i += 2;
                    continue;
                }
                let mut end = i + 1;
                while end < len && is_sqlite_ident_byte(bytes[end]) {
                    end += 1;
                }
                if end > i + 1 {
                    let token = &sql[i..end];
                    if !specs
                        .iter()
                        .any(|s| matches!(&s.kind, ParamKind::Named(name) if name == token))
                    {
                        let index = next_index;
                        next_index += 1;
                        specs.push(SqlParamSpec {
                            index,
                            kind: ParamKind::Named(token.to_string()),
                            label: token.to_string(),
                            cache_key: token.to_string(),
                        });
                    }
                    i = end;
                } else {
                    i += 1;
                }
            }
            _ => {
                i += 1;
            }
        }
    }

    specs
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_named_numbered_and_anonymous_params_ignoring_literals_and_comments() {
        let sql = "\
            -- ignore :comment and ?\n\
            SELECT * FROM users /* ?2 :block */\n\
            WHERE org = ':quoted' AND \"col?1\" = :org_id\n\
              AND age >= ? AND score > ?5 AND role = :org_id AND tag = @tag AND flag = ?;\
        ";
        let params = extract_statement_parameters(sql);
        assert_eq!(params.len(), 5);

        assert_eq!(params[0].index, 1);
        assert_eq!(params[0].label, ":org_id");

        assert_eq!(params[1].index, 2);
        assert_eq!(params[1].label, "? (#1)");

        assert_eq!(params[2].index, 5);
        assert_eq!(params[2].label, "?5");

        assert_eq!(params[3].index, 6);
        assert_eq!(params[3].label, "@tag");

        assert_eq!(params[4].index, 7);
        assert_eq!(params[4].label, "? (#2)");
    }

    #[test]
    fn extracts_postgres_numbered_dollar_params_and_ignores_casts_and_dollar_quotes() {
        let sql = "SELECT $2::text, $$ignored :a $1$$, $1 FROM t WHERE id = $1;";
        let params = extract_statement_parameters(sql);
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].index, 2);
        assert_eq!(params[0].label, "$2");
        assert_eq!(params[1].index, 1);
        assert_eq!(params[1].label, "$1");
    }

    #[test]
    fn parses_auto_and_explicit_bind_value_modes() {
        assert_eq!(
            parse_bind_value("42", ParamTypeMode::Auto, ":id").unwrap(),
            CellValue::Integer(42)
        );
        assert_eq!(
            parse_bind_value("3.5", ParamTypeMode::Auto, ":price").unwrap(),
            CellValue::Float(3.5)
        );
        assert_eq!(
            parse_bind_value("02138", ParamTypeMode::Auto, ":zip").unwrap(),
            CellValue::Text("02138".into())
        );
        assert_eq!(
            parse_bind_value("42", ParamTypeMode::Text, ":code").unwrap(),
            CellValue::Text("42".into())
        );
        assert_eq!(
            parse_bind_value("ignored", ParamTypeMode::Null, ":opt").unwrap(),
            CellValue::Null
        );
        assert!(parse_bind_value("abc", ParamTypeMode::Integer, ":id").is_err());
    }

    #[test]
    fn builds_dense_vector_with_null_gaps() {
        let dense = dense_param_values(&[
            (1, CellValue::Integer(10)),
            (3, CellValue::Text("x".into())),
        ]);
        assert_eq!(
            dense,
            vec![
                CellValue::Integer(10),
                CellValue::Null,
                CellValue::Text("x".into()),
            ]
        );
    }

    #[test]
    fn mysql_ignores_hash_comments_backslash_escapes_and_user_variables() {
        let sql = "SELECT @user_var, @@version, 'don\\'t ?' FROM t # ignore ?\nWHERE id = ?;";
        let params = extract_statement_parameters_for(SqlDialect::MySql, sql);
        assert_eq!(params.len(), 1);
        assert_eq!(params[0].kind, ParamKind::Anonymous);
        assert_eq!(params[0].index, 1);
    }
}
