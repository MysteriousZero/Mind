use super::super::dialect::SqlDialect;
use super::super::lexer::{is_ident_char, strip_identifier_quotes};

pub(super) struct CursorIdentifier {
    pub qualifier: Option<String>,
    pub name: String,
    pub start: usize,
}

fn find_quoted_token_at(
    dialect: SqlDialect,
    stmt: &str,
    cursor: usize,
) -> Option<(usize, usize, String)> {
    let bytes = stmt.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();

        if b == b'-' && next == Some(b'-') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && next == Some(b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'\'' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if b == b'"' || (b == b'`' && matches!(dialect, SqlDialect::Sqlite | SqlDialect::MySql)) {
            let q = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == q {
                    if bytes.get(i + 1) == Some(&q) {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if cursor >= start && cursor <= i {
                return Some((start, i, strip_identifier_quotes(dialect, &stmt[start..i])));
            }
            continue;
        }
        if dialect == SqlDialect::Sqlite && b == b'[' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b']' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            if cursor >= start && cursor <= i {
                return Some((start, i, strip_identifier_quotes(dialect, &stmt[start..i])));
            }
            continue;
        }
        i += 1;
    }

    None
}

fn extract_qualifier_before(dialect: SqlDialect, stmt: &str, token_start: usize) -> Option<String> {
    let before = stmt[..token_start].trim_end();
    if !before.ends_with('.') {
        return None;
    }
    let before_dot = before[..before.len() - 1].trim_end();
    let last_ch = before_dot.chars().next_back()?;

    if last_ch == '"'
        || (last_ch == '`' && matches!(dialect, SqlDialect::Sqlite | SqlDialect::MySql))
        || (last_ch == ']' && dialect == SqlDialect::Sqlite)
    {
        let open_ch = if last_ch == ']' { '[' } else { last_ch };
        let open_idx = before_dot[..before_dot.len() - last_ch.len_utf8()].rfind(open_ch)?;
        return Some(strip_identifier_quotes(dialect, &before_dot[open_idx..]));
    }

    if is_ident_char(last_ch) {
        let mut q_start = before_dot.len();
        while q_start > 0 {
            let ch = before_dot[..q_start].chars().next_back().unwrap();
            if is_ident_char(ch) {
                q_start -= ch.len_utf8();
            } else {
                break;
            }
        }
        return Some(before_dot[q_start..].to_string());
    }

    None
}

pub(super) fn identifier_at_cursor(
    dialect: SqlDialect,
    stmt: &str,
    rel_cursor: usize,
) -> Option<CursorIdentifier> {
    if let Some((start, _end, name)) = find_quoted_token_at(dialect, stmt, rel_cursor) {
        if name.is_empty() {
            return None;
        }
        let qualifier = extract_qualifier_before(dialect, stmt, start);
        return Some(CursorIdentifier {
            qualifier,
            name,
            start,
        });
    }

    // Bare identifier spanning `rel_cursor` (either character under cursor or immediately left).
    let mut start = rel_cursor.min(stmt.len());
    let mut end = start;

    let left_is_ident = start > 0 && stmt[..start].chars().next_back().is_some_and(is_ident_char);
    let right_is_ident = end < stmt.len() && stmt[end..].chars().next().is_some_and(is_ident_char);

    if !left_is_ident && !right_is_ident {
        return None;
    }

    while start > 0 {
        let ch = stmt[..start].chars().next_back().unwrap();
        if is_ident_char(ch) {
            start -= ch.len_utf8();
        } else {
            break;
        }
    }
    while end < stmt.len() {
        let ch = stmt[end..].chars().next().unwrap();
        if is_ident_char(ch) {
            end += ch.len_utf8();
        } else {
            break;
        }
    }

    let name = stmt[start..end].to_string();
    if name.is_empty() {
        return None;
    }
    let qualifier = extract_qualifier_before(dialect, stmt, start);
    Some(CursorIdentifier {
        qualifier,
        name,
        start,
    })
}
