use super::super::dialect::SqlDialect;
use super::scan::next_lexeme;
use super::{
    RawLexemeKind, SqlToken, StatementSpan, scan_sql_statements, split_statement_spans,
    strip_identifier_quotes,
};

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
