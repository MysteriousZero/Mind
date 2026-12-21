use crate::db::schema::{SchemaObjectType, SchemaSnapshot};
use crate::services::sql::definition::DefinitionTarget;

pub fn split_mql_statement_spans(source: &str) -> Vec<(usize, usize)> {
    let bytes = source.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0usize;
    let mut stmt_start = 0usize;
    let mut depth = 0usize;
    let mut in_str: Option<u8> = None;
    let mut has_code = false;

    let push_span = |spans: &mut Vec<(usize, usize)>, start: usize, end: usize| {
        if let Some(slice) = source.get(start..end) {
            let trimmed_start = start + (slice.len() - slice.trim_start().len());
            let trimmed_end = trimmed_start + slice.trim().len();
            if trimmed_start < trimmed_end {
                spans.push((trimmed_start, trimmed_end));
            }
        }
    };

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            let ch = source[i..].chars().next().unwrap_or(' ');
            if b == b'\\' && i + 1 < bytes.len() {
                i += ch.len_utf8();
                if let Some(next_ch) = source[i..].chars().next() {
                    i += next_ch.len_utf8();
                }
                continue;
            }
            if b == q {
                in_str = None;
            }
            i += ch.len_utf8();
            continue;
        }

        if b == b'"' || b == b'\'' {
            in_str = Some(b);
            has_code = true;
            i += 1;
            continue;
        }

        if b == b'/' {
            if bytes.get(i + 1) == Some(&b'/') {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                if !has_code {
                    stmt_start = i.min(bytes.len());
                }
                continue;
            }
            if bytes.get(i + 1) == Some(&b'*') {
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        i += 2;
                        break;
                    }
                    let ch = source[i..].chars().next().unwrap_or(' ');
                    i += ch.len_utf8();
                }
                if !has_code {
                    stmt_start = i;
                }
                continue;
            }
            // Regex literal `/pattern/flags`
            has_code = true;
            i += 1;
            while i < bytes.len() {
                let ch = source[i..].chars().next().unwrap_or('/');
                i += ch.len_utf8();
                if ch == '\\' && i < bytes.len() {
                    if let Some(esc) = source[i..].chars().next() {
                        i += esc.len_utf8();
                    }
                    continue;
                }
                if ch == '/' {
                    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    break;
                }
            }
            continue;
        }

        match b {
            b'(' | b'[' | b'{' => {
                has_code = true;
                depth += 1;
            }
            b')' | b']' | b'}' => {
                has_code = true;
                depth = depth.saturating_sub(1);
            }
            b';' if depth == 0 => {
                if has_code {
                    push_span(&mut spans, stmt_start, i);
                }
                i += 1;
                stmt_start = i;
                has_code = false;
                continue;
            }
            b'\n' if depth == 0 && has_code => {
                // Continue across newlines if the next non-whitespace/comment token starts with `.`
                let mut look = i + 1;
                while look < bytes.len() {
                    if bytes[look].is_ascii_whitespace() {
                        look += 1;
                    } else if bytes[look] == b'/' && bytes.get(look + 1) == Some(&b'/') {
                        while look < bytes.len() && bytes[look] != b'\n' {
                            look += 1;
                        }
                    } else {
                        break;
                    }
                }
                let prev_was_dot = source[stmt_start..i].trim_end().ends_with('.');
                let next_is_dot = bytes.get(look) == Some(&b'.');
                if !prev_was_dot && !next_is_dot {
                    push_span(&mut spans, stmt_start, i);
                    i += 1;
                    stmt_start = i;
                    has_code = false;
                    continue;
                }
            }
            _ if !b.is_ascii_whitespace() => {
                has_code = true;
            }
            _ => {}
        }

        let ch = source[i..].chars().next().unwrap_or(' ');
        i += ch.len_utf8();
    }

    if has_code {
        push_span(&mut spans, stmt_start, bytes.len());
    }
    spans
}

pub fn mql_statement_at_offset(source: &str, cursor_byte: usize) -> Option<(usize, usize)> {
    let spans = split_mql_statement_spans(source);
    if spans.is_empty() {
        return None;
    }
    if let Some(&found) = spans
        .iter()
        .find(|&&(start, end)| cursor_byte >= start && cursor_byte <= end)
    {
        return Some(found);
    }
    spans
        .iter()
        .rev()
        .find(|&&(start, _)| start <= cursor_byte)
        .copied()
        .or_else(|| spans.first().copied())
}

pub fn resolve_mql_definition(
    source: &str,
    cursor_byte: usize,
    schema: Option<&SchemaSnapshot>,
) -> Option<DefinitionTarget> {
    let snap = schema?;
    let (stmt_start, stmt_end) = mql_statement_at_offset(source, cursor_byte)?;
    let stmt = source.get(stmt_start..stmt_end)?;
    let rel_cursor = cursor_byte.saturating_sub(stmt_start).min(stmt.len());

    // Match `db.<collection>` or `db."<collection>"` when cursor is on the collection segment.
    let trimmed_offset = stmt.len() - stmt.trim_start().len();
    let rest = stmt.trim_start();
    let after_db = rest.strip_prefix("db.")?;
    let coll_start = trimmed_offset + 3;

    let (coll_name, coll_end) = if let Some(inner) = after_db.strip_prefix('"') {
        let mut esc = false;
        let mut found = None;
        for (idx, ch) in inner.char_indices() {
            if esc {
                esc = false;
                continue;
            }
            if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                found = Some(idx);
                break;
            }
        }
        let close_idx = found?;
        let raw = &inner[..close_idx];
        (
            raw.replace("\\\"", "\"").replace("\\\\", "\\"),
            coll_start + 1 + close_idx + 1,
        )
    } else {
        let len = after_db
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$')
            .unwrap_or(after_db.len());
        if len == 0 {
            return None;
        }
        (after_db[..len].to_string(), coll_start + len)
    };

    if rel_cursor < coll_start || rel_cursor > coll_end {
        return None;
    }

    if let Some(table) = snap.tables.iter().find(|t| t.name == coll_name) {
        return Some(DefinitionTarget::Table {
            table_name: table.name.clone(),
        });
    }
    if let Some(obj) = snap
        .objects
        .iter()
        .find(|o| o.name == coll_name && o.object_type == SchemaObjectType::View)
    {
        return Some(DefinitionTarget::Object {
            object_type: obj.object_type.clone(),
            table_name: obj.table_name.clone(),
            name: obj.name.clone(),
        });
    }
    None
}
