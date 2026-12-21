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

fn parse_hex4(input: &str, pos: usize) -> DbResult<u16> {
    let hex = input.get(pos..pos + 4).ok_or_else(|| DbError::SqlInput {
        message: "Incomplete \\uXXXX escape in string literal.".into(),
        offset: Some(pos),
    })?;
    u16::from_str_radix(hex, 16).map_err(|_| DbError::SqlInput {
        message: format!("Invalid Unicode escape '\\u{hex}' in string literal."),
        offset: Some(pos),
    })
}

fn scan_string_literal(input: &str, start: usize, quote: u8) -> DbResult<(String, usize)> {
    let bytes = input.as_bytes();
    let mut i = start + 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            let esc_offset = i;
            i += 1;
            let Some(esc_ch) = input[i..].chars().next() else {
                return Err(DbError::SqlInput {
                    message: "Unterminated string escape in MongoDB command.".into(),
                    offset: Some(start),
                });
            };
            i += esc_ch.len_utf8();
            match esc_ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{0008}'),
                'f' => out.push('\u{000C}'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                'u' => {
                    let code = parse_hex4(input, i)?;
                    i += 4;
                    if (0xD800..=0xDBFF).contains(&code) {
                        if !input[i..].starts_with("\\u") {
                            return Err(DbError::SqlInput {
                                message: "Unpaired high surrogate in string literal.".into(),
                                offset: Some(esc_offset),
                            });
                        }
                        i += 2;
                        let low = parse_hex4(input, i)?;
                        if !(0xDC00..=0xDFFF).contains(&low) {
                            return Err(DbError::SqlInput {
                                message: "Invalid low surrogate in string literal.".into(),
                                offset: Some(esc_offset),
                            });
                        }
                        i += 4;
                        let combined = 0x10000
                            + ((u32::from(code) - 0xD800) << 10)
                            + (u32::from(low) - 0xDC00);
                        let ch = char::from_u32(combined).ok_or_else(|| DbError::SqlInput {
                            message: "Invalid Unicode surrogate pair in string literal.".into(),
                            offset: Some(esc_offset),
                        })?;
                        out.push(ch);
                    } else if (0xDC00..=0xDFFF).contains(&code) {
                        return Err(DbError::SqlInput {
                            message: "Unpaired low surrogate in string literal.".into(),
                            offset: Some(esc_offset),
                        });
                    } else {
                        let ch =
                            char::from_u32(u32::from(code)).ok_or_else(|| DbError::SqlInput {
                                message: "Invalid Unicode scalar in string literal.".into(),
                                offset: Some(esc_offset),
                            })?;
                        out.push(ch);
                    }
                }
                other => {
                    return Err(DbError::SqlInput {
                        message: format!("Invalid escape sequence '\\{other}' in string literal."),
                        offset: Some(esc_offset),
                    });
                }
            }
        } else if b == quote {
            return Ok((out, i + 1));
        } else {
            let ch = input[i..].chars().next().ok_or_else(|| DbError::SqlInput {
                message: "Unterminated string literal.".into(),
                offset: Some(start),
            })?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Err(DbError::SqlInput {
        message: "Unterminated string literal in MongoDB command.".into(),
        offset: Some(start),
    })
}

fn scan_regex_literal(input: &str, start: usize) -> DbResult<(String, String, usize)> {
    let bytes = input.as_bytes();
    let mut i = start + 1;
    let mut pattern = String::new();
    let mut closed = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i += 1;
            let Some(ch) = input[i..].chars().next() else {
                return Err(DbError::SqlInput {
                    message: "Unterminated regex escape in `/.../`.".into(),
                    offset: Some(start),
                });
            };
            pattern.push('\\');
            pattern.push(ch);
            i += ch.len_utf8();
        } else if b == b'/' {
            i += 1;
            closed = true;
            break;
        } else {
            let ch = input[i..].chars().next().unwrap_or('/');
            pattern.push(ch);
            i += ch.len_utf8();
        }
    }
    if !closed {
        return Err(DbError::SqlInput {
            message: "Unterminated regex literal `/.../`.".into(),
            offset: Some(start),
        });
    }
    let flags_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    Ok((pattern, input[flags_start..i].to_string(), i))
}

fn scan_number(input: &str, start: usize) -> DbResult<(MqlTokenKind, usize)> {
    let bytes = input.as_bytes();
    let mut i = start;
    if bytes[i] == b'-' {
        i += 1;
    }
    let mut has_dot = false;
    let mut has_exp = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            i += 1;
        } else if b == b'.' && !has_dot && !has_exp {
            has_dot = true;
            i += 1;
        } else if (b == b'e' || b == b'E') && !has_exp {
            has_exp = true;
            i += 1;
            if bytes.get(i).is_some_and(|&s| s == b'+' || s == b'-') {
                i += 1;
            }
        } else {
            break;
        }
    }
    let is_float = has_dot || has_exp;
    let slice = &input[start..i];
    if is_float {
        let f = slice.parse::<f64>().map_err(|_| DbError::SqlInput {
            message: format!("Invalid number '{slice}'."),
            offset: Some(start),
        })?;
        Ok((MqlTokenKind::Float(f), i))
    } else {
        let n = slice.parse::<i64>().map_err(|_| DbError::SqlInput {
            message: format!("Invalid integer '{slice}'."),
            offset: Some(start),
        })?;
        Ok((MqlTokenKind::Int(n), i))
    }
}

fn is_mql_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_mql_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}
