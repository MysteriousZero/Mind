use crate::db::mongodb::parse_mql_diagnostic;
use crate::db::schema::SchemaSnapshot;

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
}
