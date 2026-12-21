mod literals;

use self::literals::{
    is_mql_ident_cont, is_mql_ident_start, scan_number, scan_regex_literal, scan_string_literal,
};
use crate::db::error::{DbError, DbResult};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum MqlTokenKind {
    Ident(String),
    String(String),
    Regex(String, String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Colon,
    Comma,
    Dot,
    Semicolon,
}

#[derive(Debug, Clone)]
pub(super) struct MqlToken {
    pub kind: MqlTokenKind,
    pub offset: usize,
}

pub(super) fn tokenize_mql(input: &str) -> DbResult<Vec<MqlToken>> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut tokens = Vec::new();
    let mut prev_was_value = false;

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment `// ...`
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment `/* ... */`
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let start = i;
            i += 2;
            let mut closed = false;
            while i + 1 < len {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(DbError::SqlInput {
                    message: "Unterminated block comment `/* ... */`.".into(),
                    offset: Some(start),
                });
            }
            continue;
        }
        // Regex literal `/pattern/flags`
        if b == b'/' && !prev_was_value {
            let (pattern, flags, next) = scan_regex_literal(input, i)?;
            tokens.push(MqlToken {
                kind: MqlTokenKind::Regex(pattern, flags),
                offset: i,
            });
            i = next;
            prev_was_value = true;
            continue;
        }
        // String literals `"..."` or `'...'`
        if b == b'"' || b == b'\'' {
            let (text, next) = scan_string_literal(input, i, b)?;
            tokens.push(MqlToken {
                kind: MqlTokenKind::String(text),
                offset: i,
            });
            i = next;
            prev_was_value = true;
            continue;
        }

        let single = match b {
            b'{' => Some(MqlTokenKind::LBrace),
            b'}' => Some(MqlTokenKind::RBrace),
            b'[' => Some(MqlTokenKind::LBracket),
            b']' => Some(MqlTokenKind::RBracket),
            b'(' => Some(MqlTokenKind::LParen),
            b')' => Some(MqlTokenKind::RParen),
            b':' => Some(MqlTokenKind::Colon),
            b',' => Some(MqlTokenKind::Comma),
            b'.' => Some(MqlTokenKind::Dot),
            b';' => Some(MqlTokenKind::Semicolon),
            _ => None,
        };
        if let Some(kind) = single {
            prev_was_value = matches!(
                kind,
                MqlTokenKind::RBrace | MqlTokenKind::RBracket | MqlTokenKind::RParen
            );
            tokens.push(MqlToken { kind, offset: i });
            i += 1;
            continue;
        }

        // Numbers (including negative)
        if b.is_ascii_digit() || (b == b'-' && bytes.get(i + 1).is_some_and(|n| n.is_ascii_digit()))
        {
            let (kind, next) = scan_number(input, i)?;
            tokens.push(MqlToken { kind, offset: i });
            i = next;
            prev_was_value = true;
            continue;
        }

        // Identifiers / keywords
        if is_mql_ident_start(b) {
            let start = i;
            i += 1;
            while i < len && is_mql_ident_cont(bytes[i]) {
                i += 1;
            }
            let word = &input[start..i];
            let kind = match word {
                "true" => MqlTokenKind::Bool(true),
                "false" => MqlTokenKind::Bool(false),
                "null" => MqlTokenKind::Null,
                _ => MqlTokenKind::Ident(word.to_string()),
            };
            prev_was_value = matches!(
                kind,
                MqlTokenKind::Bool(_) | MqlTokenKind::Null | MqlTokenKind::Ident(_)
            );
            tokens.push(MqlToken {
                kind,
                offset: start,
            });
            continue;
        }

        let ch = input[i..].chars().next().unwrap_or('?');
        return Err(DbError::SqlInput {
            message: format!("Unexpected character '{ch}' in MongoDB command."),
            offset: Some(i),
        });
    }

    Ok(tokens)
}
