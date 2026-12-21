use crate::db::mongodb::parse_mql_diagnostic;
use crate::db::schema::{SchemaObjectType, SchemaSnapshot};
use crate::services::sql::definition::DefinitionTarget;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MqlDiagnostic {
    pub offset: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MqlCompletionItem {
    pub label: String,
    pub insert_text: String,
    pub detail: String,
}

/// Clean extension point for a future external MQL Language Server (LSP).
pub trait MqlLanguageProvider {
    fn validate(&self, source: &str) -> Vec<MqlDiagnostic>;
    fn format(&self, source: &str) -> String;
    fn complete(&self, prefix: &str, schema: Option<&SchemaSnapshot>) -> Vec<MqlCompletionItem>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BuiltinMqlLanguageProvider;

impl MqlLanguageProvider for BuiltinMqlLanguageProvider {
    fn validate(&self, source: &str) -> Vec<MqlDiagnostic> {
        validate_mql(source)
    }

    fn format(&self, source: &str) -> String {
        format_mql(source)
    }

    fn complete(&self, prefix: &str, schema: Option<&SchemaSnapshot>) -> Vec<MqlCompletionItem> {
        suggest_mql_completions(prefix, schema)
    }
}

pub fn validate_mql(source: &str) -> Vec<MqlDiagnostic> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    match parse_mql_diagnostic(source) {
        Ok(()) => Vec::new(),
        Err((offset, message)) => vec![MqlDiagnostic { offset, message }],
    }
}

pub fn format_mql(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + 32);
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut indent = 0usize;
    let mut in_str: Option<u8> = None;

    let push_indent = |buf: &mut String, level: usize| {
        for _ in 0..level {
            buf.push_str("  ");
        }
    };

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            let ch = source[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            if b == b'\\' && i + 1 < bytes.len() {
                i += ch.len_utf8();
                if let Some(next_ch) = source[i..].chars().next() {
                    out.push(next_ch);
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
            out.push(b as char);
            i += 1;
            continue;
        }

        if b == b'/' {
            if bytes.get(i + 1) == Some(&b'/') {
                while i < bytes.len() {
                    let ch = source[i..].chars().next().unwrap_or('\n');
                    out.push(ch);
                    i += ch.len_utf8();
                    if ch == '\n' {
                        push_indent(&mut out, indent);
                        break;
                    }
                }
                continue;
            }
            if bytes.get(i + 1) == Some(&b'*') {
                out.push_str("/*");
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        out.push_str("*/");
                        i += 2;
                        break;
                    }
                    let ch = source[i..].chars().next().unwrap_or(' ');
                    out.push(ch);
                    i += ch.len_utf8();
                }
                continue;
            }
            // Regex literal `/pattern/flags`
            out.push('/');
            i += 1;
            while i < bytes.len() {
                let ch = source[i..].chars().next().unwrap_or('/');
                out.push(ch);
                i += ch.len_utf8();
                if ch == '\\' && i < bytes.len() {
                    if let Some(esc) = source[i..].chars().next() {
                        out.push(esc);
                        i += esc.len_utf8();
                    }
                    continue;
                }
                if ch == '/' {
                    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                        out.push(bytes[i] as char);
                        i += 1;
                    }
                    break;
                }
            }
            continue;
        }

        if b.is_ascii_whitespace() {
            if !out.ends_with([' ', '\n', '(', '[', '{']) {
                out.push(' ');
            }
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }

        match b {
            b'{' | b'[' => {
                if out.ends_with(' ') && out.chars().rev().nth(1) == Some(':') {
                    // keep single space after `:`
                }
                out.push(b as char);
                indent += 1;
                out.push('\n');
                push_indent(&mut out, indent);
            }
            b'}' | b']' => {
                while out.ends_with(' ') {
                    out.pop();
                }
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                indent = indent.saturating_sub(1);
                push_indent(&mut out, indent);
                out.push(b as char);
            }
            b',' => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push(',');
                out.push('\n');
                push_indent(&mut out, indent);
            }
            b':' => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(": ");
            }
            _ => {
                let ch = source[i..].chars().next().unwrap_or(' ');
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
        }
        i += 1;
    }

    out.trim().to_string()
}

const MQL_METHODS: &[(&str, &str, &str)] = &[
    ("find", "find({})", "Query documents"),
    ("findOne", "findOne({})", "Find first matching document"),
    (
        "countDocuments",
        "countDocuments({})",
        "Count matching documents",
    ),
    (
        "estimatedDocumentCount",
        "estimatedDocumentCount()",
        "Fast metadata count",
    ),
    (
        "distinct",
        "distinct(\"field\", {})",
        "Distinct field values",
    ),
    ("aggregate", "aggregate([])", "Aggregation pipeline"),
    ("insertOne", "insertOne({})", "Insert single document"),
    ("insertMany", "insertMany([])", "Insert multiple documents"),
    (
        "updateOne",
        "updateOne({}, {\"$set\": {}})",
        "Update single document",
    ),
    (
        "updateMany",
        "updateMany({}, {\"$set\": {}})",
        "Update matching documents",
    ),
    ("deleteOne", "deleteOne({})", "Delete single document"),
    ("deleteMany", "deleteMany({})", "Delete matching documents"),
    (
        "explain",
        "explain(\"executionStats\").find({})",
        "Explain query plan",
    ),
    ("createIndex", "createIndex({\"field\": 1})", "Create index"),
    ("dropIndex", "dropIndex(\"name\")", "Drop index"),
];

pub fn suggest_mql_completions(
    prefix: &str,
    schema: Option<&SchemaSnapshot>,
) -> Vec<MqlCompletionItem> {
    let needle = prefix.trim().to_ascii_lowercase();
    let mut items = Vec::new();

    if let Some(snap) = schema {
        for table in &snap.tables {
            if needle.is_empty() || table.name.to_ascii_lowercase().starts_with(&needle) {
                items.push(MqlCompletionItem {
                    label: table.name.clone(),
                    insert_text: format_mql_collection_member(&table.name),
                    detail: "Collection".into(),
                });
            }
        }
    }

    for &(name, snippet, detail) in MQL_METHODS {
        if needle.is_empty() || name.to_ascii_lowercase().starts_with(&needle) {
            items.push(MqlCompletionItem {
                label: name.into(),
                insert_text: snippet.into(),
                detail: detail.into(),
            });
        }
    }

    items
}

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

fn is_valid_mql_ident(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == b'_' || first == b'$')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
}

fn format_mql_collection_member(name: &str) -> String {
    if is_valid_mql_ident(name) {
        name.to_string()
    } else {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_formats_mql_and_suggests_completions() {
        assert!(validate_mql(r#"db.users.find({"active": true})"#).is_empty());
        assert!(!validate_mql("db.users.find({").is_empty());

        let formatted = format_mql(r#"db.users.find({"a":1,"b":[1,2]})"#);
        assert!(formatted.contains('\n'));
        assert!(formatted.contains("\"a\": 1"));

        let comps = suggest_mql_completions("find", None);
        assert!(comps.iter().any(|c| c.label == "find"));
        assert!(comps.iter().any(|c| c.label == "findOne"));
    }

    #[test]
    fn splits_mql_statements_respecting_nesting_strings_comments_and_regex() {
        let script = r#"
// first query
db.users.find({ "note": "a;b\n//c", "re": /^foo;bar\/baz/i })
  .sort({ "name": 1 })
  .limit(10);

/* block comment with ; */
db.orders.insertOne({ "items": [1, 2], "status": "ok" })
"#;
        let spans = split_mql_statement_spans(script);
        assert_eq!(spans.len(), 2);
        let first = &script[spans[0].0..spans[0].1];
        let second = &script[spans[1].0..spans[1].1];
        assert!(first.contains("db.users.find"));
        assert!(first.contains(".limit(10)"));
        assert!(second.starts_with("db.orders.insertOne"));

        let at_first = mql_statement_at_offset(script, spans[0].0 + 5).unwrap();
        assert_eq!(at_first, spans[0]);
        let at_second = mql_statement_at_offset(script, spans[1].0 + 5).unwrap();
        assert_eq!(at_second, spans[1]);
    }

    #[test]
    fn resolves_mql_collection_and_view_definitions() {
        use crate::db::schema::{SchemaObject, TableSchema};
        let schema = SchemaSnapshot {
            tables: vec![
                TableSchema {
                    name: "users".into(),
                    columns: vec![],
                    foreign_keys: vec![],
                },
                TableSchema {
                    name: "orders.2026".into(),
                    columns: vec![],
                    foreign_keys: vec![],
                },
            ],
            objects: vec![SchemaObject {
                name: "active_users".into(),
                object_type: SchemaObjectType::View,
                table_name: None,
                detail: None,
                sql: None,
            }],
            ..Default::default()
        };

        let q1 = r#"db.users.find({"active": true})"#;
        assert_eq!(
            resolve_mql_definition(q1, 4, Some(&schema)),
            Some(DefinitionTarget::Table {
                table_name: "users".into()
            })
        );
        // Cursor inside find() arguments should not resolve to a SQL column/table.
        assert_eq!(resolve_mql_definition(q1, 18, Some(&schema)), None);

        let q2 = r#"db."orders.2026".countDocuments({})"#;
        assert_eq!(
            resolve_mql_definition(q2, 6, Some(&schema)),
            Some(DefinitionTarget::Table {
                table_name: "orders.2026".into()
            })
        );

        let q3 = r#"db.active_users.find({})"#;
        assert_eq!(
            resolve_mql_definition(q3, 5, Some(&schema)),
            Some(DefinitionTarget::Object {
                object_type: SchemaObjectType::View,
                table_name: None,
                name: "active_users".into()
            })
        );
    }
}
