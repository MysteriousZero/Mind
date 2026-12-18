use super::{
    RawLexeme, RawLexemeKind, StatementTracker, scan_delimited_quote, scan_line_comment,
    scan_punctuation, scan_whitespace, scan_word,
};

#[derive(Default)]
pub(super) struct MySqlStatementTracker;
impl StatementTracker for MySqlStatementTracker {
    fn on_word(&mut self, _: &str) {}
    fn in_body(&self) -> bool {
        false
    }
    fn reset(&mut self) {}
}

pub(super) fn strip_quoted_ident(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('`') && s.ends_with('`')) || (s.starts_with('"') && s.ends_with('"')))
    {
        s[1..s.len() - 1].replace("``", "`").replace("\"\"", "\"")
    } else {
        s.to_string()
    }
}

pub(super) fn next_lexeme(sql: &str, start: usize) -> RawLexeme {
    let b = sql.as_bytes();
    let c = b[start];
    let next = b.get(start + 1).copied();
    if c.is_ascii_whitespace() {
        return RawLexeme {
            start,
            end: scan_whitespace(b, start),
            body_start: start,
            closed: true,
            kind: RawLexemeKind::Whitespace,
        };
    }
    if c == b'#'
        || (c == b'-'
            && next == Some(b'-')
            && b.get(start + 2).is_some_and(|x| x.is_ascii_whitespace()))
    {
        let (end, closed) = if c == b'#' {
            let e = sql[start..]
                .find('\n')
                .map(|n| start + n)
                .unwrap_or(sql.len());
            (e, e < sql.len())
        } else {
            scan_line_comment(b, start)
        };
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::LineComment,
        };
    }
    if c == b'/' && next == Some(b'*') {
        let end = sql[start + 2..]
            .find("*/")
            .map(|n| start + 2 + n + 2)
            .unwrap_or(sql.len());
        return RawLexeme {
            start,
            end,
            body_start: start + 2,
            closed: end <= sql.len() && sql.get(end.saturating_sub(2)..end) == Some("*/"),
            kind: RawLexemeKind::BlockComment,
        };
    }
    if c == b'`' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b'`', false);
        return RawLexeme {
            start,
            end,
            body_start: start + 1,
            closed,
            kind: RawLexemeKind::QuotedIdent,
        };
    }
    if c == b'"' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b'"', true);
        return RawLexeme {
            start,
            end,
            body_start: start + 1,
            closed,
            kind: RawLexemeKind::QuotedIdent,
        };
    }
    if c == b'\'' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b'\'', true);
        return RawLexeme {
            start,
            end,
            body_start: start + 1,
            closed,
            kind: RawLexemeKind::StringLiteral,
        };
    }
    if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
        let end = scan_word(b, start);
        return RawLexeme {
            start,
            end,
            body_start: start,
            closed: true,
            kind: RawLexemeKind::Word,
        };
    }
    let end = scan_punctuation(sql, start);
    let kind = match c {
        b'.' => RawLexemeKind::Dot,
        b',' => RawLexemeKind::Comma,
        b'(' => RawLexemeKind::LParen,
        b')' => RawLexemeKind::RParen,
        b';' => RawLexemeKind::Semicolon,
        _ => RawLexemeKind::Punct,
    };
    RawLexeme {
        start,
        end,
        body_start: start,
        closed: true,
        kind,
    }
}
