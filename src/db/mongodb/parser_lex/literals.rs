use super::MqlTokenKind;
use crate::db::error::{DbError, DbResult};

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

pub(super) fn scan_string_literal(
    input: &str,
    start: usize,
    quote: u8,
) -> DbResult<(String, usize)> {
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

pub(super) fn scan_regex_literal(input: &str, start: usize) -> DbResult<(String, String, usize)> {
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

pub(super) fn scan_number(input: &str, start: usize) -> DbResult<(MqlTokenKind, usize)> {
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

pub(super) fn is_mql_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

pub(super) fn is_mql_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}
