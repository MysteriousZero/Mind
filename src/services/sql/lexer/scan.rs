use super::super::dialect::SqlDialect;
use super::{RawLexeme, RawLexemeKind, is_ident_char, mysql, postgres, sqlite};

pub fn scan_whitespace(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

pub fn scan_line_comment(bytes: &[u8], start: usize) -> (usize, bool) {
    let mut i = start + 2;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            return (i, true);
        }
        i += 1;
    }
    (bytes.len(), false)
}

pub fn scan_delimited_quote(
    sql: &str,
    start: usize,
    open_len: usize,
    quote: u8,
    allow_backslash_escape: bool,
) -> (usize, bool) {
    let bytes = sql.as_bytes();
    let mut i = start + open_len;
    while i < bytes.len() {
        let b = bytes[i];
        if allow_backslash_escape && b == b'\\' {
            if i + 1 < bytes.len() {
                let next_ch = sql[i + 1..].chars().next().unwrap();
                i += 1 + next_ch.len_utf8();
                continue;
            }
            return (bytes.len(), false);
        }
        if b == quote {
            if bytes.get(i + 1) == Some(&quote) {
                i += 2;
            } else {
                return (i + 1, true);
            }
        } else if b < 0x80 {
            i += 1;
        } else {
            i += sql[i..].chars().next().unwrap().len_utf8();
        }
    }
    (bytes.len(), false)
}

pub fn scan_bracket_ident(bytes: &[u8], start: usize) -> (usize, bool) {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b']' {
            return (i + 1, true);
        }
        i += 1;
    }
    (bytes.len(), false)
}

pub fn scan_word(sql: &str, start: usize) -> Option<usize> {
    let first = sql[start..].chars().next()?;
    if !is_ident_char(first) {
        return None;
    }
    let mut i = start + first.len_utf8();
    while i < sql.len() {
        let ch = sql[i..].chars().next().unwrap();
        if is_ident_char(ch) {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    Some(i)
}

pub fn scan_punctuation(sql: &str, start: usize) -> usize {
    let ch = sql[start..].chars().next().unwrap();
    start + ch.len_utf8()
}

pub fn next_lexeme(dialect: SqlDialect, sql: &str, start: usize) -> RawLexeme {
    match dialect {
        SqlDialect::Sqlite => sqlite::next_lexeme(sql, start),
        SqlDialect::PostgreSql => postgres::next_lexeme(sql, start),
        SqlDialect::MySql => mysql::next_lexeme(sql, start),
    }
}

pub fn is_cursor_blocked_in_lexeme(lexeme: &RawLexeme, cursor: usize) -> bool {
    match lexeme.kind {
        RawLexemeKind::LineComment => {
            cursor >= lexeme.body_start.saturating_sub(1) && cursor <= lexeme.end
        }
        RawLexemeKind::BlockComment | RawLexemeKind::StringLiteral => {
            cursor >= lexeme.body_start && (cursor < lexeme.end || !lexeme.closed)
        }
        _ => false,
    }
}
