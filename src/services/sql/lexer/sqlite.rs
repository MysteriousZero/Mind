use super::{
    RawLexeme, RawLexemeKind, StatementTracker, scan_bracket_ident, scan_delimited_quote,
    scan_line_comment, scan_punctuation, scan_whitespace, scan_word,
};

#[derive(Default)]
pub(super) struct SqliteStatementTracker {
    word_index: usize,
    saw_create: bool,
    is_create_trigger: bool,
    in_trigger_body: bool,
    case_depth: usize,
}

impl StatementTracker for SqliteStatementTracker {
    fn on_word(&mut self, word: &str) {
        if self.in_trigger_body {
            if word.eq_ignore_ascii_case("CASE") {
                self.case_depth += 1;
            } else if word.eq_ignore_ascii_case("END") {
                if self.case_depth > 0 {
                    self.case_depth -= 1;
                } else {
                    self.in_trigger_body = false;
                }
            }
            return;
        }

        if self.word_index == 0 && word.eq_ignore_ascii_case("CREATE") {
            self.saw_create = true;
        } else if self.word_index == 1 && self.saw_create {
            if word.eq_ignore_ascii_case("TRIGGER") {
                self.is_create_trigger = true;
            } else if !word.eq_ignore_ascii_case("TEMP")
                && !word.eq_ignore_ascii_case("TEMPORARY")
            {
                self.saw_create = false;
            }
        } else if self.word_index == 2 && self.saw_create {
            if word.eq_ignore_ascii_case("TRIGGER") {
                self.is_create_trigger = true;
            }
            self.saw_create = false;
        } else if self.is_create_trigger && word.eq_ignore_ascii_case("BEGIN") {
            self.in_trigger_body = true;
            self.case_depth = 0;
        }

        self.word_index += 1;
    }

    fn in_body(&self) -> bool {
        self.in_trigger_body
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

    if b == b'/' && next == Some(b'*') {
        let (end, closed) = scan_non_nested_block_comment(bytes, start);
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::BlockComment,
        };
    }

    // SQLite blob literal: X'...' or x'...'
    if matches!(b, b'X' | b'x') && next == Some(b'\'') {
        let (end, closed) = scan_delimited_quote(sql, start, 2, b'\'', false);
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::StringLiteral,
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

    if b == b'"' || b == b'`' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b, false);
        return RawLexeme {
            start,
            end,
            body_start: (start + 1).min(end),
            closed,
            kind: RawLexemeKind::QuotedIdent,
        };
    }

    if b == b'[' {
        let (end, closed) = scan_bracket_ident(bytes, start);
        return RawLexeme {
            start,
            end,
            body_start: (start + 1).min(end),
            closed,
            kind: RawLexemeKind::QuotedIdent,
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

fn scan_non_nested_block_comment(bytes: &[u8], start: usize) -> (usize, bool) {
    let mut i = start + 2;
    while i + 1 < bytes.len() {
        if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            return (i + 2, true);
        }
        i += 1;
    }
    (bytes.len(), false)
}

pub(super) fn strip_quoted_ident(trimmed: &str) -> String {
    if trimmed.len() >= 2 {
        if (trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('`') && trimmed.ends_with('`'))
        {
            let inner = &trimmed[1..trimmed.len() - 1];
            let q = trimmed.chars().next().unwrap();
            return inner.replace(&format!("{q}{q}"), &q.to_string());
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            return trimmed[1..trimmed.len() - 1].to_string();
        }
    }
    trimmed.to_string()
}
