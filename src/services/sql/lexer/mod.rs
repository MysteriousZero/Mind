mod mysql;
mod postgres;
mod sqlite;

use super::dialect::SqlDialect;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqlToken {
    Word { text: String, start: usize },
    Dot(usize),
    Comma(usize),
    LParen(usize),
    RParen(usize),
    TypeCast(usize),
    Punct(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatementSpan {
    pub raw_start: usize,
    pub trimmed_start: usize,
    pub end_no_semi: usize,
    pub end_with_semi: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RawLexemeKind {
    Whitespace,
    LineComment,
    BlockComment,
    StringLiteral,
    QuotedIdent,
    Word,
    Dot,
    Comma,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Semicolon,
    TypeCast,
    Punct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RawLexeme {
    pub start: usize,
    pub end: usize,
    pub body_start: usize,
    pub closed: bool,
    pub kind: RawLexemeKind,
}

pub(super) trait StatementTracker {
    fn on_word(&mut self, word: &str);
    fn in_body(&self) -> bool;
    fn reset(&mut self);
}

pub fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

pub fn strip_identifier_quotes(dialect: SqlDialect, raw: &str) -> String {
    let trimmed = raw.trim();
    match dialect {
        SqlDialect::Sqlite => sqlite::strip_quoted_ident(trimmed),
        SqlDialect::PostgreSql => postgres::strip_quoted_ident(trimmed),
        SqlDialect::MySql => mysql::strip_quoted_ident(trimmed),
    }
}

pub fn is_clause_boundary_word(upper: &str) -> bool {
    matches!(
        upper,
        "SELECT"
            | "FROM"
            | "WHERE"
            | "JOIN"
            | "INNER"
            | "LEFT"
            | "RIGHT"
            | "FULL"
            | "CROSS"
            | "NATURAL"
            | "OUTER"
            | "ON"
            | "USING"
            | "GROUP"
            | "HAVING"
            | "ORDER"
            | "LIMIT"
            | "OFFSET"
            | "UNION"
            | "INTERSECT"
            | "EXCEPT"
            | "SET"
            | "VALUES"
            | "RETURNING"
            | "AND"
            | "OR"
            | "AS"
            | "WINDOW"
    )
}

pub(super) fn scan_whitespace(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

pub(super) fn scan_line_comment(bytes: &[u8], start: usize) -> (usize, bool) {
    let mut i = start + 2;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            return (i, true);
        }
        i += 1;
    }
    (bytes.len(), false)
}

pub(super) fn scan_delimited_quote(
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

pub(super) fn scan_bracket_ident(bytes: &[u8], start: usize) -> (usize, bool) {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b']' {
            return (i + 1, true);
        }
        i += 1;
    }
    (bytes.len(), false)
}

pub(super) fn scan_word(sql: &str, start: usize) -> Option<usize> {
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

pub(super) fn scan_punctuation(sql: &str, start: usize) -> usize {
    let ch = sql[start..].chars().next().unwrap();
    start + ch.len_utf8()
}

pub(super) fn next_lexeme(dialect: SqlDialect, sql: &str, start: usize) -> RawLexeme {
    match dialect {
        SqlDialect::Sqlite => sqlite::next_lexeme(sql, start),
        SqlDialect::PostgreSql => postgres::next_lexeme(sql, start),
        SqlDialect::MySql => mysql::next_lexeme(sql, start),
    }
}

fn is_cursor_blocked_in_lexeme(lexeme: &RawLexeme, cursor: usize) -> bool {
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

struct ScanResult {
    spans: Vec<StatementSpan>,
    terminators: Vec<usize>,
    cursor_blocked: bool,
}

fn scan_sql_statements(dialect: SqlDialect, sql: &str, cursor: Option<usize>) -> ScanResult {
    let clamped_cursor = cursor.map(|c| c.min(sql.len()));
    let mut spans = Vec::new();
    let mut terminators = Vec::new();
    let mut raw_start = 0usize;
    let mut i = 0usize;

    let mut cursor_blocked = false;
    let mut recorded_cursor = false;
    let mut active_delim = String::from(";");
    let mut at_stmt_start = true;

    let mut sqlite_tracker = sqlite::SqliteStatementTracker::default();
    let mut pg_tracker = postgres::PostgresStatementTracker::default();
    let mut mysql_tracker = mysql::MySqlStatementTracker::default();
    let tracker: &mut dyn StatementTracker = match dialect {
        SqlDialect::Sqlite => &mut sqlite_tracker,
        SqlDialect::PostgreSql => &mut pg_tracker,
        SqlDialect::MySql => &mut mysql_tracker,
    };

    let push_span = |spans: &mut Vec<StatementSpan>,
                     raw_start: usize,
                     raw_end_no_semi: usize,
                     end_with_semi: usize| {
        let slice = &sql[raw_start..raw_end_no_semi];
        let leading_ws = slice.len() - slice.trim_start().len();
        let trimmed_start = raw_start + leading_ws;
        let end_no_semi = trimmed_start + sql[trimmed_start..raw_end_no_semi].trim_end().len();
        if trimmed_start < end_no_semi {
            spans.push(StatementSpan {
                raw_start,
                trimmed_start,
                end_no_semi,
                end_with_semi,
            });
        }
    };

    while i < sql.len() {
        if dialect == SqlDialect::MySql
            && at_stmt_start
            && let Some((new_delim, next_pos)) = mysql::parse_delimiter_directive(sql, i)
        {
            active_delim = new_delim;
            raw_start = next_pos;
            i = next_pos;
            tracker.reset();
            continue;
        }

        if dialect == SqlDialect::MySql
            && active_delim != ";"
            && sql[i..].starts_with(&active_delim)
        {
            terminators.push(i);
            let end_with_delim = i + active_delim.len();
            push_span(&mut spans, raw_start, i, end_with_delim);
            raw_start = end_with_delim;
            i = end_with_delim;
            at_stmt_start = true;
            tracker.reset();
            continue;
        }

        let lexeme = next_lexeme(dialect, sql, i);

        if let Some(c) = clamped_cursor
            && !recorded_cursor
        {
            let captures_cursor = match lexeme.kind {
                RawLexemeKind::LineComment => c <= lexeme.end,
                _ => c < lexeme.end || (!lexeme.closed && c <= lexeme.end),
            };
            if captures_cursor {
                cursor_blocked = is_cursor_blocked_in_lexeme(&lexeme, c);
                recorded_cursor = true;
            }
        }

        match lexeme.kind {
            RawLexemeKind::Word => {
                at_stmt_start = false;
                tracker.on_word(&sql[lexeme.start..lexeme.end]);
            }
            RawLexemeKind::Semicolon if active_delim == ";" && !tracker.in_body() => {
                terminators.push(lexeme.start);
                push_span(&mut spans, raw_start, lexeme.start, lexeme.end);
                raw_start = lexeme.end;
                at_stmt_start = true;
                tracker.reset();
            }
            RawLexemeKind::QuotedIdent
            | RawLexemeKind::StringLiteral
            | RawLexemeKind::LParen
            | RawLexemeKind::Dot
            | RawLexemeKind::Comma
            | RawLexemeKind::LBracket
            | RawLexemeKind::TypeCast
            | RawLexemeKind::Punct => {
                at_stmt_start = false;
            }
            _ => {}
        }

        i = lexeme.end;
    }

    push_span(&mut spans, raw_start, sql.len(), sql.len());
    ScanResult {
        spans,
        terminators,
        cursor_blocked,
    }
}

pub fn split_statement_spans(dialect: SqlDialect, sql: &str) -> Vec<StatementSpan> {
    scan_sql_statements(dialect, sql, None).spans
}

#[cfg(test)]
pub fn split_statements(dialect: SqlDialect, input: &str) -> Vec<&str> {
    split_statement_spans(dialect, input)
        .into_iter()
        .map(|span| &input[span.trimmed_start..span.end_no_semi])
        .collect()
}

pub fn statement_span_at_offset(
    dialect: SqlDialect,
    input: &str,
    cursor_byte: usize,
) -> Option<StatementSpan> {
    let cursor_byte = cursor_byte.min(input.len());
    let spans = split_statement_spans(dialect, input);
    if spans.is_empty() {
        return None;
    }

    let line_start = input[..cursor_byte].rfind('\n').map_or(0, |idx| idx + 1);
    let line_end = input[cursor_byte..]
        .find('\n')
        .map_or(input.len(), |idx| cursor_byte + idx);

    // 1. Cursor is inside a statement or directly after its semicolon.
    if let Some(span) = spans
        .iter()
        .find(|s| cursor_byte >= s.trimmed_start && cursor_byte <= s.end_with_semi)
    {
        return Some(*span);
    }

    // 2. Cursor is in leading whitespace on the same line as a statement start.
    if let Some(span) = spans.iter().find(|s| {
        s.trimmed_start >= line_start
            && s.trimmed_start <= line_end
            && cursor_byte <= s.trimmed_start
    }) {
        return Some(*span);
    }

    // 3. Cursor is in trailing whitespace on the same line after a statement ends.
    if let Some(span) = spans.iter().rev().find(|s| {
        s.end_with_semi >= line_start
            && s.end_with_semi <= line_end
            && s.end_with_semi <= cursor_byte
    }) {
        return Some(*span);
    }

    None
}

#[cfg(test)]
pub fn statement_at_offset(dialect: SqlDialect, input: &str, cursor_byte: usize) -> Option<&str> {
    statement_span_at_offset(dialect, input, cursor_byte)
        .map(|span| &input[span.trimmed_start..span.end_no_semi])
}

/// Extract the statement containing `cursor_byte_offset`, returning
/// `(statement_slice, offset_within_statement, inside_comment_or_string)`.
pub fn active_statement_at_cursor(
    dialect: SqlDialect,
    sql: &str,
    cursor: usize,
) -> (&str, usize, bool) {
    let (_, stmt, rel_cursor, cursor_blocked) =
        active_statement_span_at_cursor(dialect, sql, cursor);
    (stmt, rel_cursor, cursor_blocked)
}

/// Extract the statement containing `cursor_byte_offset`, returning
/// `(stmt_start_byte, statement_slice, offset_within_statement, inside_comment_or_string)`.
pub fn active_statement_span_at_cursor(
    dialect: SqlDialect,
    sql: &str,
    cursor: usize,
) -> (usize, &str, usize, bool) {
    let clamped_cursor = cursor.min(sql.len());
    let scan = scan_sql_statements(dialect, sql, Some(clamped_cursor));
    let stmt_start = scan
        .terminators
        .iter()
        .rfind(|&&pos| pos < clamped_cursor)
        .map_or(0, |&pos| pos + 1);
    let stmt_end = scan
        .terminators
        .iter()
        .find(|&&pos| pos >= clamped_cursor)
        .copied()
        .unwrap_or(sql.len());

    let stmt = &sql[stmt_start..stmt_end];
    let rel_cursor = clamped_cursor.saturating_sub(stmt_start).min(stmt.len());
    (stmt_start, stmt, rel_cursor, scan.cursor_blocked)
}

pub fn tokenize_sql(dialect: SqlDialect, sql: &str) -> Vec<SqlToken> {
    let mut tokens = Vec::new();
    let mut i = 0usize;

    while i < sql.len() {
        let lexeme = next_lexeme(dialect, sql, i);
        match lexeme.kind {
            RawLexemeKind::Whitespace
            | RawLexemeKind::LineComment
            | RawLexemeKind::BlockComment => {}
            RawLexemeKind::StringLiteral => {
                tokens.push(SqlToken::Punct(lexeme.end));
            }
            RawLexemeKind::QuotedIdent => {
                tokens.push(SqlToken::Word {
                    text: strip_identifier_quotes(dialect, &sql[lexeme.start..lexeme.end]),
                    start: lexeme.start,
                });
            }
            RawLexemeKind::Word => {
                tokens.push(SqlToken::Word {
                    text: sql[lexeme.start..lexeme.end].to_string(),
                    start: lexeme.start,
                });
            }
            RawLexemeKind::Dot => tokens.push(SqlToken::Dot(lexeme.start)),
            RawLexemeKind::Comma => tokens.push(SqlToken::Comma(lexeme.start)),
            RawLexemeKind::LParen => tokens.push(SqlToken::LParen(lexeme.start)),
            RawLexemeKind::RParen => tokens.push(SqlToken::RParen(lexeme.start)),
            RawLexemeKind::TypeCast => tokens.push(SqlToken::TypeCast(lexeme.start)),
            RawLexemeKind::LBracket
            | RawLexemeKind::RBracket
            | RawLexemeKind::Semicolon
            | RawLexemeKind::Punct => {
                tokens.push(SqlToken::Punct(lexeme.start));
            }
        }
        i = lexeme.end;
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::{
        SqlDialect, SqlToken, active_statement_at_cursor, split_statements, statement_at_offset,
        strip_identifier_quotes, tokenize_sql,
    };

    #[test]
    fn splits_statements_ignoring_semicolons_in_quotes_and_comments() {
        let sql = "
            -- comment with ;
            INSERT INTO notes VALUES ('a;b');
            /* block ; comment */
            SELECT * FROM notes;
        ";
        assert_eq!(
            split_statements(SqlDialect::Sqlite, sql),
            vec![
                "-- comment with ;\n            INSERT INTO notes VALUES ('a;b')",
                "/* block ; comment */\n            SELECT * FROM notes",
            ]
        );
    }

    #[test]
    fn finds_statement_anywhere_on_the_same_line() {
        let sql = "  SELECT 1;   \nSELECT 'a;b';\n\nSELECT 3;\n";

        assert_eq!(
            statement_at_offset(SqlDialect::Sqlite, sql, 0),
            Some("SELECT 1")
        );
        assert_eq!(
            statement_at_offset(SqlDialect::Sqlite, sql, 6),
            Some("SELECT 1")
        );
        assert_eq!(
            statement_at_offset(SqlDialect::Sqlite, sql, 11),
            Some("SELECT 1")
        );
        assert_eq!(
            statement_at_offset(SqlDialect::Sqlite, sql, 14),
            Some("SELECT 1")
        );

        let line2_start = sql.find("SELECT 'a;b'").unwrap();
        assert_eq!(
            statement_at_offset(SqlDialect::Sqlite, sql, line2_start + 10),
            Some("SELECT 'a;b'")
        );

        let blank_line = sql.find("\n\n").unwrap() + 1;
        assert_eq!(
            statement_at_offset(SqlDialect::Sqlite, sql, blank_line),
            None
        );
    }

    #[test]
    fn keeps_create_trigger_begin_end_as_single_statement() {
        let sql = "\
CREATE TRIGGER trg_loan_insert
AFTER INSERT ON loans
BEGIN
    INSERT INTO loan_audit (loan_id, action, new_status)
    VALUES (NEW.id, 'INSERT', NEW.status);
    UPDATE counters SET n = CASE WHEN NEW.status = 'open' THEN n + 1 ELSE n END;
END;
SELECT 1;";

        let stmts = split_statements(SqlDialect::Sqlite, sql);
        assert_eq!(stmts.len(), 2);
        assert!(stmts[0].starts_with("CREATE TRIGGER trg_loan_insert"));
        assert!(stmts[0].ends_with("END"));
        assert_eq!(stmts[1], "SELECT 1");

        let end_pos = sql.find("END;").unwrap();
        assert_eq!(
            statement_at_offset(SqlDialect::Sqlite, sql, end_pos),
            Some(stmts[0])
        );

        let tx_sql = "BEGIN; SELECT 1; COMMIT;";
        assert_eq!(
            split_statements(SqlDialect::Sqlite, tx_sql),
            vec!["BEGIN", "SELECT 1", "COMMIT"]
        );
    }

    #[test]
    fn postgres_dollar_quoting_preserves_semicolons_and_mismatched_tags() {
        let sql = "\
CREATE FUNCTION audit_fn() RETURNS trigger AS $body$
BEGIN
    INSERT INTO logs(msg) VALUES ('a;b $$not-end$$');
    RETURN NEW;
END;
$body$ LANGUAGE plpgsql;
DO $$ BEGIN PERFORM 1; PERFORM 2; END; $$;
SELECT $1::int;";

        let stmts = split_statements(SqlDialect::PostgreSql, sql);
        assert_eq!(stmts.len(), 3);
        assert!(stmts[0].contains("$body$ LANGUAGE plpgsql"));
        assert!(stmts[1].starts_with("DO $$"));
        assert_eq!(stmts[2], "SELECT $1::int");

        let inside_body = sql.find("PERFORM 1").unwrap();
        assert_eq!(
            statement_at_offset(SqlDialect::PostgreSql, sql, inside_body),
            Some(stmts[1])
        );
        let (_, _, blocked) = active_statement_at_cursor(SqlDialect::PostgreSql, sql, inside_body);
        assert!(blocked);
    }

    #[test]
    fn postgres_tokenizes_type_casts_nested_comments_escapes_and_arrays() {
        let sql = "\
/* outer /* inner ; */ still comment */
SELECT u.id::uuid, E'it\\'s;ok', arr[1] FROM public.\"User\" u;";

        let stmts = split_statements(SqlDialect::PostgreSql, sql);
        assert_eq!(stmts.len(), 1);

        let tokens = tokenize_sql(SqlDialect::PostgreSql, "SELECT u.id::uuid, arr[1]");
        assert!(matches!(tokens.get(4), Some(SqlToken::TypeCast(_))));
        assert!(matches!(
            tokens.get(5),
            Some(SqlToken::Word { text, .. }) if text == "uuid"
        ));
        assert!(matches!(
            tokens.get(7),
            Some(SqlToken::Word { text, .. }) if text == "arr"
        ));
        assert!(matches!(tokens.get(8), Some(SqlToken::Punct(_))));
        assert!(matches!(
            tokens.get(9),
            Some(SqlToken::Word { text, .. }) if text == "1"
        ));
    }

    #[test]
    fn postgres_tracks_begin_atomic_without_breaking_regular_transactions() {
        let sql = "\
BEGIN;
SELECT 1;
COMMIT;
CREATE FUNCTION add_one(x int) RETURNS int
BEGIN ATOMIC
    SELECT x + 1;
END;
SELECT 2;";

        let stmts = split_statements(SqlDialect::PostgreSql, sql);
        assert_eq!(stmts.len(), 5);
        assert_eq!(stmts[0], "BEGIN");
        assert_eq!(stmts[1], "SELECT 1");
        assert_eq!(stmts[2], "COMMIT");
        assert!(stmts[3].starts_with("CREATE FUNCTION add_one"));
        assert!(stmts[3].ends_with("END"));
        assert_eq!(stmts[4], "SELECT 2");
    }

    #[test]
    fn mysql_handles_hash_comments_backticks_escapes_and_routine_bodies() {
        let sql = "\
# hash comment with ;
SELECT `col``name`, 'it\\'s; fine' FROM `users`;
CREATE PROCEDURE bump()
BEGIN
    IF 1 = 1 THEN
        SET @x = 1;
    END IF;
    SELECT @x;
END;
SELECT 2;";
        let stmts = split_statements(SqlDialect::MySql, sql);
        assert_eq!(stmts.len(), 3);
        assert!(stmts[0].contains("`col``name`"));
        assert!(stmts[1].starts_with("CREATE PROCEDURE bump"));
        assert!(stmts[1].ends_with("END"));
        assert_eq!(stmts[2], "SELECT 2");

        assert_eq!(
            strip_identifier_quotes(SqlDialect::MySql, "`col``name`"),
            "col`name"
        );
        assert_eq!(
            strip_identifier_quotes(SqlDialect::MySql, "\"a``b\""),
            "a``b"
        );
    }

    #[test]
    fn mysql_splits_scripts_with_delimiter_directives() {
        let sql = "\
DELIMITER //
CREATE PROCEDURE p()
BEGIN
    SELECT 1;
END//
DELIMITER ;
SELECT 2;";
        let stmts = split_statements(SqlDialect::MySql, sql);
        assert_eq!(stmts.len(), 2);
        assert!(stmts[0].starts_with("CREATE PROCEDURE p()"));
        assert!(stmts[0].ends_with("END"));
        assert_eq!(stmts[1], "SELECT 2");
    }
}
