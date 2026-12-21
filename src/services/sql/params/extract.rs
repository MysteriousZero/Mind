use super::super::dialect::SqlDialect;
use super::{ParamKind, SqlParamSpec, find_dollar_tag_end, is_sqlite_ident_byte};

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
