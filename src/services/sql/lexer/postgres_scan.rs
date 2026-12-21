pub(super) fn scan_nested_block_comment(bytes: &[u8], start: usize) -> (usize, bool) {
    let mut depth = 1usize;
    let mut i = start + 2;
    while i + 1 < bytes.len() {
        if bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth += 1;
            i += 2;
        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return (i, true);
            }
        } else {
            i += 1;
        }
    }
    (bytes.len(), false)
}

fn is_pg_tag_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_' || !ch.is_ascii()
}

fn is_pg_tag_cont(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || !ch.is_ascii()
}

/// Parses a PostgreSQL dollar-quoted delimiter (`$$` or `$tag$`) at `start` and
/// returns `(body_start, end_byte, closed)` if a valid opening tag is present.
pub(super) fn scan_dollar_quoted_string(sql: &str, start: usize) -> Option<(usize, usize, bool)> {
    let bytes = sql.as_bytes();
    if bytes.get(start) != Some(&b'$') {
        return None;
    }

    let mut idx = start + 1;
    if bytes.get(idx) != Some(&b'$') {
        let first = sql[idx..].chars().next()?;
        if !is_pg_tag_start(first) {
            return None;
        }
        idx += first.len_utf8();
        while idx < sql.len() {
            if bytes[idx] == b'$' {
                break;
            }
            let ch = sql[idx..].chars().next()?;
            if !is_pg_tag_cont(ch) {
                return None;
            }
            idx += ch.len_utf8();
        }
        if bytes.get(idx) != Some(&b'$') {
            return None;
        }
    }

    let tag_end = idx + 1;
    let tag = &bytes[start..tag_end];
    let body_start = tag_end;

    let mut scan = body_start;
    while scan + tag.len() <= bytes.len() {
        if &bytes[scan..scan + tag.len()] == tag {
            return Some((body_start, scan + tag.len(), true));
        }
        scan += 1;
    }

    Some((body_start, bytes.len(), false))
}

pub(super) fn strip_quoted_ident(trimmed: &str) -> String {
    if let Some(rest) = trimmed
        .strip_prefix("U&")
        .or_else(|| trimmed.strip_prefix("u&"))
        && rest.len() >= 2
        && rest.starts_with('"')
        && rest.ends_with('"')
    {
        return rest[1..rest.len() - 1].replace("\"\"", "\"");
    }
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        return trimmed[1..trimmed.len() - 1].replace("\"\"", "\"");
    }
    trimmed.to_string()
}
