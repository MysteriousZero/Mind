mod mysql;
mod postgres;
mod postgres_scan;
mod scan;
mod sqlite;
mod statements;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use scan::is_cursor_blocked_in_lexeme;
pub(in crate::services::sql) use scan::{
    next_lexeme, scan_bracket_ident, scan_delimited_quote, scan_line_comment, scan_punctuation,
    scan_whitespace, scan_word,
};
#[cfg(test)]
pub use statements::statement_at_offset;
pub use statements::{
    active_statement_at_cursor, active_statement_span_at_cursor, statement_span_at_offset,
    tokenize_sql,
};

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
        SqlDialect::PostgreSql => postgres_scan::strip_quoted_ident(trimmed),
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

pub(super) struct ScanResult {
    pub(super) spans: Vec<StatementSpan>,
    terminators: Vec<usize>,
    cursor_blocked: bool,
}

pub(super) fn scan_sql_statements(
    dialect: SqlDialect,
    sql: &str,
    cursor: Option<usize>,
) -> ScanResult {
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
