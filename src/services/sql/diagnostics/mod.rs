mod rules;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use rules::{check_structural_rules, scan_statement_tokens};
use std::collections::HashSet;

use super::dialect::SqlDialect;
use super::lexer::{is_ident_char, split_statement_spans, strip_identifier_quotes};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlDiagnostic {
    pub start_byte: usize,
    pub end_byte: usize,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalDiagnosticsReport {
    pub diagnostics: Vec<SqlDiagnostic>,
    pub valid_statements: Vec<(usize, String)>,
    pub pending_objects: HashSet<String>,
}

#[derive(Debug, Clone)]
pub(super) struct LexToken {
    pub(super) kind: LexKind,
    pub(super) text: String,
    pub(super) start: usize,
    pub(super) end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LexKind {
    Word,
    String,
    Comma,
    LParen,
    RParen,
    Operator,
    Other,
}

pub fn line_col_at_byte(sql: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = clamp_to_char_boundary(sql, byte_offset);
    let prefix = &sql[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let line_start = prefix.rfind('\n').map(|pos| pos + 1).unwrap_or(0);
    let column = prefix[line_start..].chars().count() + 1;
    (line, column)
}

pub fn clamp_to_char_boundary(text: &str, mut byte_offset: usize) -> usize {
    byte_offset = byte_offset.min(text.len());
    while byte_offset > 0 && !text.is_char_boundary(byte_offset) {
        byte_offset -= 1;
    }
    byte_offset
}

pub fn expand_error_span(sql: &str, abs_byte_offset: usize) -> (usize, usize) {
    if sql.is_empty() {
        return (0, 0);
    }
    let pos = clamp_to_char_boundary(sql, abs_byte_offset);
    let rest = &sql[pos..];

    if let Some(first_ch) = rest.chars().next()
        && !first_ch.is_whitespace()
    {
        if is_ident_char(first_ch) {
            let mut end = pos + first_ch.len_utf8();
            while end < sql.len() {
                let ch = sql[end..].chars().next().unwrap();
                if is_ident_char(ch) {
                    end += ch.len_utf8();
                } else {
                    break;
                }
            }
            return (pos, end);
        }
        if matches!(first_ch, '\'' | '"' | '`') {
            let mut end = pos + first_ch.len_utf8();
            while end < sql.len() {
                let ch = sql[end..].chars().next().unwrap();
                end += ch.len_utf8();
                if ch == first_ch {
                    break;
                }
            }
            return (pos, end);
        }
        return (pos, pos + first_ch.len_utf8());
    }

    let before = sql[..pos].trim_end();
    if before.is_empty() {
        let next_end = sql.chars().next().map(|c| c.len_utf8()).unwrap_or(0);
        return (0, next_end);
    }

    let last_ch = before.chars().next_back().unwrap();
    let end = before.len();
    let mut start = end - last_ch.len_utf8();
    if is_ident_char(last_ch) {
        while start > 0 {
            let ch = before[..start].chars().next_back().unwrap();
            if is_ident_char(ch) {
                start -= ch.len_utf8();
            } else {
                break;
            }
        }
    }
    (start, end)
}

pub(super) fn make_diagnostic(
    sql: &str,
    start_byte: usize,
    end_byte: usize,
    message: impl Into<String>,
) -> SqlDiagnostic {
    let start = clamp_to_char_boundary(sql, start_byte);
    let mut end = clamp_to_char_boundary(sql, end_byte.max(start));
    if end == start && start < sql.len() {
        end = start + sql[start..].chars().next().unwrap().len_utf8();
    }
    let (line, column) = line_col_at_byte(sql, start);
    SqlDiagnostic {
        start_byte: start,
        end_byte: end,
        line,
        column,
        message: message.into(),
    }
}

fn record_created_object_name(
    dialect: SqlDialect,
    tokens: &[LexToken],
    pending_objects: &mut HashSet<String>,
) {
    let Some(first) = tokens.first() else {
        return;
    };
    if !first.text.eq_ignore_ascii_case("CREATE") {
        return;
    }
    let mut i = 1usize;
    if matches!(tokens.get(i), Some(t) if t.text.eq_ignore_ascii_case("OR"))
        && matches!(tokens.get(i + 1), Some(t) if t.text.eq_ignore_ascii_case("REPLACE"))
    {
        i += 2;
    }
    if matches!(tokens.get(i), Some(t) if t.text.eq_ignore_ascii_case("TEMP")
        || t.text.eq_ignore_ascii_case("TEMPORARY")
        || t.text.eq_ignore_ascii_case("MATERIALIZED")
        || t.text.eq_ignore_ascii_case("FOREIGN"))
    {
        i += 1;
    }
    let Some(kind_tok) = tokens.get(i) else {
        return;
    };
    if !matches!(
        kind_tok.text.to_ascii_uppercase().as_str(),
        "TABLE" | "VIEW" | "TYPE"
    ) {
        return;
    }
    i += 1;

    if matches!(tokens.get(i), Some(t) if t.text.eq_ignore_ascii_case("IF"))
        && matches!(tokens.get(i + 1), Some(t) if t.text.eq_ignore_ascii_case("NOT"))
        && matches!(tokens.get(i + 2), Some(t) if t.text.eq_ignore_ascii_case("EXISTS"))
    {
        i += 3;
    }

    if let Some(first_ident) = tokens.get(i)
        && first_ident.kind == LexKind::Word
    {
        let first_name = strip_identifier_quotes(dialect, &first_ident.text);
        if matches!(tokens.get(i + 1), Some(dot) if dot.text == ".")
            && let Some(second_ident) = tokens.get(i + 2)
            && second_ident.kind == LexKind::Word
        {
            let second_name = strip_identifier_quotes(dialect, &second_ident.text);
            if !first_name.is_empty() && !second_name.is_empty() {
                pending_objects.insert(format!("{first_name}.{second_name}").to_ascii_lowercase());
                pending_objects.insert(second_name.to_ascii_lowercase());
            }
        } else if !first_name.is_empty() {
            pending_objects.insert(first_name.to_ascii_lowercase());
        }
    }
}

pub fn analyze_sql(dialect: SqlDialect, sql: &str) -> LocalDiagnosticsReport {
    let mut diagnostics = Vec::new();
    let mut valid_statements = Vec::new();
    let mut pending_objects = HashSet::new();

    for span in split_statement_spans(dialect, sql) {
        let (tokens, has_lexical_error) = scan_statement_tokens(
            dialect,
            sql,
            span.trimmed_start,
            span.end_no_semi,
            &mut diagnostics,
        );

        if tokens.is_empty() {
            continue;
        }

        record_created_object_name(dialect, &tokens, &mut pending_objects);

        let has_structural_error = if !has_lexical_error {
            check_structural_rules(sql, &tokens, &mut diagnostics)
        } else {
            false
        };

        if !has_lexical_error && !has_structural_error {
            let trimmed = &sql[span.trimmed_start..span.end_no_semi];
            if !trimmed.is_empty() {
                valid_statements.push((span.trimmed_start, trimmed.to_string()));
            }
        }
    }

    LocalDiagnosticsReport {
        diagnostics,
        valid_statements,
        pending_objects,
    }
}

pub fn build_sqlite_diagnostic(
    sql: &str,
    statement_offset: usize,
    token_offset: usize,
    message: &str,
) -> SqlDiagnostic {
    let abs = statement_offset.saturating_add(token_offset).min(sql.len());
    let (start_byte, end_byte) = expand_error_span(sql, abs);
    make_diagnostic(sql, start_byte, end_byte, message)
}
