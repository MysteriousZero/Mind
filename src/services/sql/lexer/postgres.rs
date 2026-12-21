use super::postgres_scan::{scan_dollar_quoted_string, scan_nested_block_comment};
use super::{
    RawLexeme, RawLexemeKind, StatementTracker, scan_delimited_quote, scan_line_comment,
    scan_punctuation, scan_whitespace, scan_word,
};

#[derive(Default)]
pub(super) struct PostgresStatementTracker {
    saw_begin: bool,
    in_atomic_body: bool,
    case_depth: usize,
}

impl StatementTracker for PostgresStatementTracker {
    fn on_word(&mut self, word: &str) {
        if self.in_atomic_body {
            if word.eq_ignore_ascii_case("CASE") {
                self.case_depth += 1;
            } else if word.eq_ignore_ascii_case("END") {
                if self.case_depth > 0 {
                    self.case_depth -= 1;
                } else {
                    self.in_atomic_body = false;
                }
            }
            return;
        }

        if self.saw_begin && word.eq_ignore_ascii_case("ATOMIC") {
            self.in_atomic_body = true;
            self.case_depth = 0;
            self.saw_begin = false;
        } else {
            self.saw_begin = word.eq_ignore_ascii_case("BEGIN");
        }
    }

    fn in_body(&self) -> bool {
        self.in_atomic_body
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

pub(super) fn next_lexeme(sql: &str, start: usize) -> RawLexeme {
    let bytes = sql.as_bytes();
    let b = bytes[start];
    let next = bytes.get(start + 1).copied();

    if b.is_ascii_whitespace() {
        return RawLexeme {
            start,
            end: scan_whitespace(bytes, start),
            body_start: start,
            closed: true,
            kind: RawLexemeKind::Whitespace,
        };
    }

    if b == b'-' && next == Some(b'-') {
        let (end, closed) = scan_line_comment(bytes, start);
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::LineComment,
        };
    }

    // PostgreSQL supports nested /* /* ... */ */ block comments.
    if b == b'/' && next == Some(b'*') {
        let (end, closed) = scan_nested_block_comment(bytes, start);
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::BlockComment,
        };
    }

    // PostgreSQL dollar-quoted string literal: $$...$$ or $tag$...$tag$.
    if b == b'$'
        && let Some((body_start, end, closed)) = scan_dollar_quoted_string(sql, start)
    {
        return RawLexeme {
            start,
            end,
            body_start,
            closed,
            kind: RawLexemeKind::StringLiteral,
        };
    }

    // PostgreSQL escape string literal: E'...' or e'...'.
    if matches!(b, b'E' | b'e') && next == Some(b'\'') {
        let (end, closed) = scan_delimited_quote(sql, start, 2, b'\'', true);
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::StringLiteral,
        };
    }

    // Prefixed PostgreSQL string literals: B'...', X'...', N'...'.
    if matches!(b, b'B' | b'b' | b'X' | b'x' | b'N' | b'n') && next == Some(b'\'') {
        let (end, closed) = scan_delimited_quote(sql, start, 2, b'\'', false);
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::StringLiteral,
        };
    }

    // Unicode string or quoted identifier: U&'...' or U&"...".
    if matches!(b, b'U' | b'u')
        && next == Some(b'&')
        && let Some(&quote @ (b'\'' | b'"')) = bytes.get(start + 2)
    {
        let (end, closed) = scan_delimited_quote(sql, start, 3, quote, false);
        let kind = if quote == b'\'' {
            RawLexemeKind::StringLiteral
        } else {
            RawLexemeKind::QuotedIdent
        };
        return RawLexeme {
            start,
            end,
            body_start: (start + 3).min(end),
            closed,
            kind,
        };
    }

    if b == b'\'' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b'\'', false);
        return RawLexeme {
            start,
            end,
            body_start: (start + 1).min(end),
            closed,
            kind: RawLexemeKind::StringLiteral,
        };
    }

    // Standard PostgreSQL quoted identifiers are double-quoted only (`[...]` is array subscript).
    if b == b'"' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b'"', false);
        return RawLexeme {
            start,
            end,
            body_start: (start + 1).min(end),
            closed,
            kind: RawLexemeKind::QuotedIdent,
        };
    }

    // PostgreSQL type cast operator `::`.
    if b == b':' && next == Some(b':') {
        return RawLexeme {
            start,
            end: start + 2,
            body_start: start + 2,
            closed: true,
            kind: RawLexemeKind::TypeCast,
        };
    }

    match b {
        b'.' => RawLexeme {
            start,
            end: start + 1,
            body_start: start + 1,
            closed: true,
            kind: RawLexemeKind::Dot,
        },
        b',' => RawLexeme {
            start,
            end: start + 1,
            body_start: start + 1,
            closed: true,
            kind: RawLexemeKind::Comma,
        },
        b'(' => RawLexeme {
            start,
            end: start + 1,
            body_start: start + 1,
            closed: true,
            kind: RawLexemeKind::LParen,
        },
        b')' => RawLexeme {
            start,
            end: start + 1,
            body_start: start + 1,
            closed: true,
            kind: RawLexemeKind::RParen,
        },
        b'[' => RawLexeme {
            start,
            end: start + 1,
            body_start: start + 1,
            closed: true,
            kind: RawLexemeKind::LBracket,
        },
        b']' => RawLexeme {
            start,
            end: start + 1,
            body_start: start + 1,
            closed: true,
            kind: RawLexemeKind::RBracket,
        },
        b';' => RawLexeme {
            start,
            end: start + 1,
            body_start: start + 1,
            closed: true,
            kind: RawLexemeKind::Semicolon,
        },
        _ => {
            if let Some(end) = scan_word(sql, start) {
                RawLexeme {
                    start,
                    end,
                    body_start: start,
                    closed: true,
                    kind: RawLexemeKind::Word,
                }
            } else {
                RawLexeme {
                    start,
                    end: scan_punctuation(sql, start),
                    body_start: start,
                    closed: true,
                    kind: RawLexemeKind::Punct,
                }
            }
        }
    }
}
