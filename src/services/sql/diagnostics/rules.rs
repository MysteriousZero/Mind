use super::super::dialect::SqlDialect;
use super::super::lexer::{RawLexemeKind, next_lexeme};
use super::{LexKind, LexToken, SqlDiagnostic, make_diagnostic};

pub(super) fn scan_statement_tokens(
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

pub(super) fn check_structural_rules(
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
