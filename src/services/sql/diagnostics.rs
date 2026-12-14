use std::collections::HashSet;

use super::dialect::SqlDialect;
use super::lexer::{
    RawLexemeKind, is_ident_char, next_lexeme, split_statement_spans, strip_identifier_quotes,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlDiagnostic {
    pub start_byte: usize,
    pub end_byte: usize,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalDiagnosticsReport {
    pub diagnostics: Vec<SqlDiagnostic>,
    pub valid_statements: Vec<(usize, String)>,
    pub pending_objects: HashSet<String>,
}

#[derive(Debug, Clone)]
struct LexToken {
    kind: LexKind,
    text: String,
    start: usize,
    end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LexKind {
    Word,
    String,
    Comma,
    LParen,
    RParen,
    Operator,
    Other,
}

pub fn line_col_at_byte(sql: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = clamp_to_char_boundary(sql, byte_offset);
    let prefix = &sql[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let line_start = prefix.rfind('\n').map(|pos| pos + 1).unwrap_or(0);
    let column = prefix[line_start..].chars().count() + 1;
    (line, column)
}

pub fn clamp_to_char_boundary(text: &str, mut byte_offset: usize) -> usize {
    byte_offset = byte_offset.min(text.len());
    while byte_offset > 0 && !text.is_char_boundary(byte_offset) {
        byte_offset -= 1;
    }
    byte_offset
}

pub fn expand_error_span(sql: &str, abs_byte_offset: usize) -> (usize, usize) {
    if sql.is_empty() {
        return (0, 0);
    }
    let pos = clamp_to_char_boundary(sql, abs_byte_offset);
    let rest = &sql[pos..];

    if let Some(first_ch) = rest.chars().next()
        && !first_ch.is_whitespace()
    {
        if is_ident_char(first_ch) {
            let mut end = pos + first_ch.len_utf8();
            while end < sql.len() {
                let ch = sql[end..].chars().next().unwrap();
                if is_ident_char(ch) {
                    end += ch.len_utf8();
                } else {
                    break;
                }
            }
            return (pos, end);
        }
        if matches!(first_ch, '\'' | '"' | '`') {
            let mut end = pos + first_ch.len_utf8();
            while end < sql.len() {
                let ch = sql[end..].chars().next().unwrap();
                end += ch.len_utf8();
                if ch == first_ch {
                    break;
                }
            }
            return (pos, end);
        }
        return (pos, pos + first_ch.len_utf8());
    }

    let before = sql[..pos].trim_end();
    if before.is_empty() {
        let next_end = sql.chars().next().map(|c| c.len_utf8()).unwrap_or(0);
        return (0, next_end);
    }

    let last_ch = before.chars().next_back().unwrap();
    let end = before.len();
    let mut start = end - last_ch.len_utf8();
    if is_ident_char(last_ch) {
        while start > 0 {
            let ch = before[..start].chars().next_back().unwrap();
            if is_ident_char(ch) {
                start -= ch.len_utf8();
            } else {
                break;
            }
        }
    }
    (start, end)
}

fn make_diagnostic(
    sql: &str,
    start_byte: usize,
    end_byte: usize,
    message: impl Into<String>,
) -> SqlDiagnostic {
    let start = clamp_to_char_boundary(sql, start_byte);
    let mut end = clamp_to_char_boundary(sql, end_byte.max(start));
    if end == start && start < sql.len() {
        end = start + sql[start..].chars().next().unwrap().len_utf8();
    }
    let (line, column) = line_col_at_byte(sql, start);
    SqlDiagnostic {
        start_byte: start,
        end_byte: end,
        line,
        column,
        message: message.into(),
    }
}

fn scan_statement_tokens(
    dialect: SqlDialect,
    full_sql: &str,
    stmt_start: usize,
    stmt_end: usize,
    diagnostics: &mut Vec<SqlDiagnostic>,
) -> (Vec<LexToken>, bool) {
    let stmt = &full_sql[stmt_start..stmt_end];
    let mut i = 0usize;
    let mut tokens = Vec::new();
    let mut has_lexical_error = false;
    let mut paren_stack: Vec<usize> = Vec::new();
    let mut bracket_stack: Vec<usize> = Vec::new();

    while i < stmt.len() {
        let lex = next_lexeme(dialect, stmt, i);
        let abs_start = stmt_start + lex.start;
        let abs_end = stmt_start + lex.end;

        match lex.kind {
            RawLexemeKind::Whitespace | RawLexemeKind::LineComment => {}
            RawLexemeKind::BlockComment => {
                if !lex.closed {
                    has_lexical_error = true;
                    diagnostics.push(make_diagnostic(
                        full_sql,
                        abs_start,
                        stmt_end,
                        "Unclosed block comment (`/* ... */`).",
                    ));
                    break;
                }
            }
            RawLexemeKind::StringLiteral => {
                if !lex.closed {
                    has_lexical_error = true;
                    let message = if stmt[lex.start..].starts_with('$') {
                        "Unclosed dollar-quoted string literal."
                    } else {
                        "Unclosed string literal."
                    };
                    diagnostics.push(make_diagnostic(full_sql, abs_start, stmt_end, message));
                    break;
                }
                tokens.push(LexToken {
                    kind: LexKind::String,
                    text: stmt[lex.start..lex.end].to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::QuotedIdent => {
                if !lex.closed {
                    has_lexical_error = true;
                    let raw = &stmt[lex.start..];
                    let message = if raw.starts_with('[') {
                        "Unclosed bracketed identifier (`[ ... ]`).".to_string()
                    } else if raw.starts_with('`') {
                        "Unclosed quoted identifier (`).".to_string()
                    } else {
                        "Unclosed quoted identifier (`\"`).".to_string()
                    };
                    diagnostics.push(make_diagnostic(full_sql, abs_start, stmt_end, message));
                    break;
                }
                tokens.push(LexToken {
                    kind: LexKind::Word,
                    text: stmt[lex.start..lex.end].to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::Comma => {
                tokens.push(LexToken {
                    kind: LexKind::Comma,
                    text: ",".to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::LParen => {
                paren_stack.push(abs_start);
                tokens.push(LexToken {
                    kind: LexKind::LParen,
                    text: "(".to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::RParen => {
                if paren_stack.pop().is_none() {
                    has_lexical_error = true;
                    diagnostics.push(make_diagnostic(
                        full_sql,
                        abs_start,
                        abs_end,
                        "Unmatched closing parenthesis `)`.",
                    ));
                }
                tokens.push(LexToken {
                    kind: LexKind::RParen,
                    text: ")".to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::LBracket => {
                bracket_stack.push(abs_start);
                tokens.push(LexToken {
                    kind: LexKind::Other,
                    text: "[".to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::RBracket => {
                if bracket_stack.pop().is_none() {
                    has_lexical_error = true;
                    diagnostics.push(make_diagnostic(
                        full_sql,
                        abs_start,
                        abs_end,
                        "Unmatched closing bracket `]`.",
                    ));
                }
                tokens.push(LexToken {
                    kind: LexKind::Other,
                    text: "]".to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::Word => {
                tokens.push(LexToken {
                    kind: LexKind::Word,
                    text: stmt[lex.start..lex.end].to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::TypeCast => {
                tokens.push(LexToken {
                    kind: LexKind::Operator,
                    text: "::".to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
            RawLexemeKind::Dot | RawLexemeKind::Semicolon | RawLexemeKind::Punct => {
                let text = &stmt[lex.start..lex.end];
                let kind = if text.starts_with(['=', '<', '>', '+', '-', '*', '/', '%', '!']) {
                    LexKind::Operator
                } else {
                    LexKind::Other
                };
                tokens.push(LexToken {
                    kind,
                    text: text.to_string(),
                    start: abs_start,
                    end: abs_end,
                });
            }
        }

        i = lex.end;
    }

    if let Some(&unclosed_pos) = paren_stack.last() {
        has_lexical_error = true;
        diagnostics.push(make_diagnostic(
            full_sql,
            unclosed_pos,
            unclosed_pos + 1,
            "Unclosed opening parenthesis `(`.",
        ));
    }
    if let Some(&unclosed_pos) = bracket_stack.last() {
        has_lexical_error = true;
        diagnostics.push(make_diagnostic(
            full_sql,
            unclosed_pos,
            unclosed_pos + 1,
            "Unclosed opening bracket `[`.",
        ));
    }

    (tokens, has_lexical_error)
}

fn check_structural_rules(
    full_sql: &str,
    tokens: &[LexToken],
    diagnostics: &mut Vec<SqlDiagnostic>,
) -> bool {
    let mut found = false;

    for (idx, tok) in tokens.iter().enumerate() {
        if tok.kind == LexKind::Comma {
            match tokens.get(idx + 1) {
                None => {
                    found = true;
                    diagnostics.push(make_diagnostic(
                        full_sql,
                        tok.start,
                        tok.end,
                        "Trailing comma at end of statement.",
                    ));
                }
                Some(next) if next.kind == LexKind::RParen => {
                    found = true;
                    diagnostics.push(make_diagnostic(
                        full_sql,
                        tok.start,
                        tok.end,
                        "Trailing comma before `)`.",
                    ));
                }
                Some(next) if next.kind == LexKind::Comma => {
                    found = true;
                    diagnostics.push(make_diagnostic(
                        full_sql,
                        next.start,
                        next.end,
                        "Unexpected consecutive comma `,`.",
                    ));
                }
                Some(next)
                    if next.kind == LexKind::Word
                        && matches!(
                            next.text.to_ascii_uppercase().as_str(),
                            "FROM"
                                | "WHERE"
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
                        ) =>
                {
                    found = true;
                    diagnostics.push(make_diagnostic(
                        full_sql,
                        tok.start,
                        tok.end,
                        format!(
                            "Trailing comma before `{}`.",
                            next.text.to_ascii_uppercase()
                        ),
                    ));
                }
                _ => {}
            }
        }

        if tok.kind == LexKind::Word {
            let upper = tok.text.to_ascii_uppercase();
            if matches!(upper.as_str(), "IN" | "VALUES")
                && let Some(lp) = tokens.get(idx + 1)
                && lp.kind == LexKind::LParen
                && let Some(rp) = tokens.get(idx + 2)
                && rp.kind == LexKind::RParen
            {
                found = true;
                diagnostics.push(make_diagnostic(
                    full_sql,
                    lp.start,
                    rp.end,
                    format!("Empty `{upper} ()` list."),
                ));
            }
        }
    }

    found
}

fn record_created_object_name(
    dialect: SqlDialect,
    tokens: &[LexToken],
    pending_objects: &mut HashSet<String>,
) {
    let Some(first) = tokens.first() else {
        return;
    };
    if !first.text.eq_ignore_ascii_case("CREATE") {
        return;
    }
    let mut i = 1usize;
    if matches!(tokens.get(i), Some(t) if t.text.eq_ignore_ascii_case("OR"))
        && matches!(tokens.get(i + 1), Some(t) if t.text.eq_ignore_ascii_case("REPLACE"))
    {
        i += 2;
    }
    if matches!(tokens.get(i), Some(t) if t.text.eq_ignore_ascii_case("TEMP")
        || t.text.eq_ignore_ascii_case("TEMPORARY")
        || t.text.eq_ignore_ascii_case("MATERIALIZED")
        || t.text.eq_ignore_ascii_case("FOREIGN"))
    {
        i += 1;
    }
    let Some(kind_tok) = tokens.get(i) else {
        return;
    };
    if !matches!(
        kind_tok.text.to_ascii_uppercase().as_str(),
        "TABLE" | "VIEW" | "TYPE"
    ) {
        return;
    }
    i += 1;

    if matches!(tokens.get(i), Some(t) if t.text.eq_ignore_ascii_case("IF"))
        && matches!(tokens.get(i + 1), Some(t) if t.text.eq_ignore_ascii_case("NOT"))
        && matches!(tokens.get(i + 2), Some(t) if t.text.eq_ignore_ascii_case("EXISTS"))
    {
        i += 3;
    }

    if let Some(first_ident) = tokens.get(i)
        && first_ident.kind == LexKind::Word
    {
        let first_name = strip_identifier_quotes(dialect, &first_ident.text);
        if matches!(tokens.get(i + 1), Some(dot) if dot.text == ".")
            && let Some(second_ident) = tokens.get(i + 2)
            && second_ident.kind == LexKind::Word
        {
            let second_name = strip_identifier_quotes(dialect, &second_ident.text);
            if !first_name.is_empty() && !second_name.is_empty() {
                pending_objects.insert(format!("{first_name}.{second_name}").to_ascii_lowercase());
                pending_objects.insert(second_name.to_ascii_lowercase());
            }
        } else if !first_name.is_empty() {
            pending_objects.insert(first_name.to_ascii_lowercase());
        }
    }
}

pub fn analyze_sql(dialect: SqlDialect, sql: &str) -> LocalDiagnosticsReport {
    let mut diagnostics = Vec::new();
    let mut valid_statements = Vec::new();
    let mut pending_objects = HashSet::new();

    for span in split_statement_spans(dialect, sql) {
        let (tokens, has_lexical_error) = scan_statement_tokens(
            dialect,
            sql,
            span.trimmed_start,
            span.end_no_semi,
            &mut diagnostics,
        );

        if tokens.is_empty() {
            continue;
        }

        record_created_object_name(dialect, &tokens, &mut pending_objects);

        let has_structural_error = if !has_lexical_error {
            check_structural_rules(sql, &tokens, &mut diagnostics)
        } else {
            false
        };

        if !has_lexical_error && !has_structural_error {
            let trimmed = &sql[span.trimmed_start..span.end_no_semi];
            if !trimmed.is_empty() {
                valid_statements.push((span.trimmed_start, trimmed.to_string()));
            }
        }
    }

    LocalDiagnosticsReport {
        diagnostics,
        valid_statements,
        pending_objects,
    }
}

pub fn build_sqlite_diagnostic(
    sql: &str,
    statement_offset: usize,
    token_offset: usize,
    message: &str,
) -> SqlDiagnostic {
    let abs = statement_offset.saturating_add(token_offset).min(sql.len());
    let (start_byte, end_byte) = expand_error_span(sql, abs);
    make_diagnostic(sql, start_byte, end_byte, message)
}

#[cfg(test)]
mod tests {
    use super::super::dialect::SqlDialect;
    use super::{analyze_sql, build_sqlite_diagnostic};

    #[test]
    fn detects_unclosed_literals_comments_and_parens() {
        let str_report = analyze_sql(SqlDialect::Sqlite, "SELECT 'unterminated;");
        assert_eq!(str_report.diagnostics.len(), 1);
        assert!(str_report.diagnostics[0].message.contains("string literal"));
        assert_eq!(str_report.diagnostics[0].line, 1);

        let paren_report = analyze_sql(SqlDialect::Sqlite, "SELECT 1;\nSELECT (1 + 2;");
        assert_eq!(paren_report.diagnostics.len(), 1);
        assert!(paren_report.diagnostics[0].message.contains("parenthesis"));
        assert_eq!(paren_report.diagnostics[0].line, 2);

        let comment_report = analyze_sql(SqlDialect::Sqlite, "/* unclosed comment\nSELECT 1;");
        assert_eq!(comment_report.diagnostics.len(), 1);
        assert!(
            comment_report.diagnostics[0]
                .message
                .contains("block comment")
        );
    }

    #[test]
    fn detects_trailing_commas_and_empty_lists() {
        let comma_report = analyze_sql(SqlDialect::Sqlite, "SELECT id, name, FROM users;");
        assert_eq!(comma_report.diagnostics.len(), 1);
        assert!(
            comma_report.diagnostics[0]
                .message
                .contains("Trailing comma before `FROM`")
        );
        assert!(comma_report.valid_statements.is_empty());

        let empty_in = analyze_sql(SqlDialect::Sqlite, "SELECT * FROM users WHERE id IN ();");
        assert_eq!(empty_in.diagnostics.len(), 1);
        assert!(empty_in.diagnostics[0].message.contains("Empty `IN ()`"));
    }

    #[test]
    fn collects_valid_statements_and_pending_created_tables() {
        let sql =
            "CREATE TABLE IF NOT EXISTS widgets (id INTEGER PRIMARY KEY);\nSELECT * FROM widgets;";
        let report = analyze_sql(SqlDialect::Sqlite, sql);
        assert!(report.diagnostics.is_empty());
        assert_eq!(report.valid_statements.len(), 2);
        assert!(report.pending_objects.contains("widgets"));
    }

    #[test]
    fn handles_postgres_dollar_quotes_nested_comments_escapes_and_arrays() {
        let valid_pg = "\
/* outer /* inner unclosed? */ closed */
CREATE FUNCTION f() RETURNS trigger AS $body$
BEGIN
    -- unclosed ( inside dollar quote and 'quote
    INSERT INTO t VALUES (E'a\\'b', $1::int);
    RETURN NEW;
END;
$body$ LANGUAGE plpgsql;
SELECT tags[1], tags::text[] FROM items WHERE name = E'it\\'s ok';";
        let ok = analyze_sql(SqlDialect::PostgreSql, valid_pg);
        assert!(ok.diagnostics.is_empty(), "{:?}", ok.diagnostics);
        assert_eq!(ok.valid_statements.len(), 2);

        let unclosed_dollar = analyze_sql(SqlDialect::PostgreSql, "SELECT $tag$unclosed;");
        assert_eq!(unclosed_dollar.diagnostics.len(), 1);
        assert!(
            unclosed_dollar.diagnostics[0]
                .message
                .contains("dollar-quoted")
        );

        let unclosed_nested = analyze_sql(
            SqlDialect::PostgreSql,
            "/* outer /* inner */ still open\nSELECT 1;",
        );
        assert_eq!(unclosed_nested.diagnostics.len(), 1);
        assert!(
            unclosed_nested.diagnostics[0]
                .message
                .contains("block comment")
        );

        let unclosed_bracket = analyze_sql(SqlDialect::PostgreSql, "SELECT tags[1 FROM items;");
        assert_eq!(unclosed_bracket.diagnostics.len(), 1);
        assert!(unclosed_bracket.diagnostics[0].message.contains("bracket"));
    }

    #[test]
    fn expands_sqlite_error_offset_to_full_token() {
        let sql = "SELECT * FORM users;";
        let diag = build_sqlite_diagnostic(sql, 0, 9, "near \"FORM\": syntax error");
        assert_eq!(&sql[diag.start_byte..diag.end_byte], "FORM");
        assert_eq!(diag.line, 1);
        assert_eq!(diag.column, 10);
    }
}
