use super::{
    RawLexeme, RawLexemeKind, StatementTracker, scan_delimited_quote, scan_line_comment,
    scan_punctuation, scan_whitespace, scan_word,
};

#[derive(Default)]
pub(super) struct MySqlStatementTracker {
    saw_create: bool,
    is_routine_or_trigger: bool,
    in_body: bool,
    nested_depth: usize,
    saw_end: bool,
}

impl StatementTracker for MySqlStatementTracker {
    fn on_word(&mut self, word: &str) {
        if self.in_body {
            if self.saw_end {
                self.saw_end = false;
                if word.eq_ignore_ascii_case("IF")
                    || word.eq_ignore_ascii_case("LOOP")
                    || word.eq_ignore_ascii_case("WHILE")
                    || word.eq_ignore_ascii_case("REPEAT")
                    || word.eq_ignore_ascii_case("CASE")
                {
                    return;
                }
                // Previous `END` closed a BEGIN block.
                if self.nested_depth > 0 {
                    self.nested_depth -= 1;
                } else {
                    self.in_body = false;
                }
            }

            if word.eq_ignore_ascii_case("BEGIN") || word.eq_ignore_ascii_case("CASE") {
                self.nested_depth += 1;
            } else if word.eq_ignore_ascii_case("END") {
                self.saw_end = true;
            }
            return;
        }

        if word.eq_ignore_ascii_case("CREATE") {
            self.saw_create = true;
            self.is_routine_or_trigger = false;
        } else if self.saw_create
            && (word.eq_ignore_ascii_case("TRIGGER")
                || word.eq_ignore_ascii_case("PROCEDURE")
                || word.eq_ignore_ascii_case("FUNCTION")
                || word.eq_ignore_ascii_case("EVENT"))
        {
            self.is_routine_or_trigger = true;
        } else if self.is_routine_or_trigger && word.eq_ignore_ascii_case("BEGIN") {
            self.in_body = true;
            self.nested_depth = 0;
            self.saw_end = false;
        }
    }

    fn in_body(&self) -> bool {
        if self.saw_end && self.nested_depth == 0 {
            return false;
        }
        self.in_body
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

pub(super) fn strip_quoted_ident(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('`') && s.ends_with('`') {
        s[1..s.len() - 1].replace("``", "`")
    } else if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].replace("\"\"", "\"")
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

    // MySQL supports `# ...` comments and `-- <ws> ...` line comments.
    if c == b'#'
        || (c == b'-'
            && next == Some(b'-')
            && b.get(start + 2)
                .is_none_or(|x| x.is_ascii_whitespace() || x.is_ascii_control()))
    {
        let (end, closed, body_offset) = if c == b'#' {
            let e = sql[start..]
                .find('\n')
                .map(|n| start + n)
                .unwrap_or(sql.len());
            (e, e < sql.len(), 1)
        } else {
            let (e, closed) = scan_line_comment(b, start);
            (e, closed, 2)
        };
        return RawLexeme {
            start,
            end,
            body_start: (start + body_offset).min(end),
            closed,
            kind: RawLexemeKind::LineComment,
        };
    }

    // MySQL block comments are non-nested.
    if c == b'/' && next == Some(b'*') {
        let (end, closed) = scan_non_nested_block_comment(b, start);
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::BlockComment,
        };
    }

    // Prefixed MySQL string literals: X'...', B'...', N'...'.
    if matches!(c, b'X' | b'x' | b'B' | b'b' | b'N' | b'n') && next == Some(b'\'') {
        let (end, closed) = scan_delimited_quote(sql, start, 2, b'\'', true);
        return RawLexeme {
            start,
            end,
            body_start: (start + 2).min(end),
            closed,
            kind: RawLexemeKind::StringLiteral,
        };
    }

    if c == b'`' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b'`', false);
        return RawLexeme {
            start,
            end,
            body_start: (start + 1).min(end),
            closed,
            kind: RawLexemeKind::QuotedIdent,
        };
    }

    if c == b'"' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b'"', true);
        return RawLexeme {
            start,
            end,
            body_start: (start + 1).min(end),
            closed,
            kind: RawLexemeKind::QuotedIdent,
        };
    }

    if c == b'\'' {
        let (end, closed) = scan_delimited_quote(sql, start, 1, b'\'', true);
        return RawLexeme {
            start,
            end,
            body_start: (start + 1).min(end),
            closed,
            kind: RawLexemeKind::StringLiteral,
        };
    }

    match c {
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

/// Parses a client-side `DELIMITER <token>` directive at the start of a statement,
/// returning `(new_delimiter, byte_offset_after_line)`.
pub(super) fn parse_delimiter_directive(sql: &str, pos: usize) -> Option<(String, usize)> {
    let rest = sql.get(pos..)?;
    let keyword = rest.get(..9)?;
    if !keyword.eq_ignore_ascii_case("DELIMITER") {
        return None;
    }
    let after_kw = rest.get(9..)?;
    let first_ws = after_kw.chars().next()?;
    if first_ws != ' ' && first_ws != '\t' {
        return None;
    }
    let line_end = rest.find('\n').map_or(rest.len(), |n| n + 1);
    let line_body = rest[9..line_end].trim();
    let delim = line_body.split_whitespace().next()?;
    if delim.is_empty() {
        return None;
    }
    Some((delim.to_string(), pos + line_end))
}
