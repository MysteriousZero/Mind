#[cfg(test)]
#[path = "tests.rs"]
mod tests;
mod tokens;
mod word;

use super::dialect::SqlDialect;
use tokens::{TokenKind, ensure_newline, push_indent, tokenize, upper_word};
use word::{FormatWordState, format_word_token};

pub fn format_sql(dialect: SqlDialect, input: &str) -> String {
    let config = dialect.config();
    let tokens = tokenize(dialect, input);
    if tokens.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(input.len() + 32);
    let mut paren_stack: Vec<bool> = Vec::new(); // true => multiline block (e.g. CREATE TABLE)
    let mut in_select_list = false;
    let mut in_create_table = false;
    let mut in_between = false;
    let mut expect_join_keyword = false;
    let mut at_statement_start = true;
    let mut i = 0;

    while i < tokens.len() {
        let token = &tokens[i];
        let prev = if i > 0 { Some(&tokens[i - 1]) } else { None };
        let prev2 = if i > 1 { Some(&tokens[i - 2]) } else { None };
        let next = tokens.get(i + 1);
        let depth = paren_stack.len();

        match token {
            TokenKind::Semicolon => {
                while out.ends_with(' ') || out.ends_with('\n') {
                    out.pop();
                }
                out.push(';');
                in_select_list = false;
                in_create_table = false;
                in_between = false;
                expect_join_keyword = false;
                at_statement_start = true;

                if next.is_some() && !matches!(next, Some(TokenKind::LineComment(_))) {
                    out.push_str("\n\n");
                }
            }

            TokenKind::LineComment(comment) => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push(' ');
                } else if out.ends_with('\n') {
                    push_indent(&mut out, depth);
                }
                out.push_str(comment);
                out.push('\n');
                if let Some(next_tok) = next
                    && !matches!(next_tok, TokenKind::Semicolon)
                {
                    push_indent(&mut out, depth);
                }
            }

            TokenKind::BlockComment(comment) => {
                if !out.is_empty() && !out.ends_with([' ', '\n', '(', '[']) {
                    out.push(' ');
                }
                out.push_str(comment);
                if !matches!(
                    next,
                    Some(
                        TokenKind::Comma
                            | TokenKind::Semicolon
                            | TokenKind::RParen
                            | TokenKind::RBracket
                            | TokenKind::TypeCast
                    )
                ) {
                    out.push(' ');
                }
            }

            TokenKind::Dot => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push('.');
            }

            TokenKind::TypeCast => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str("::");
            }

            TokenKind::LBracket => {
                let attach_tight = matches!(
                    prev,
                    Some(
                        TokenKind::Word(_)
                            | TokenKind::QuotedIdent(_)
                            | TokenKind::RParen
                            | TokenKind::RBracket
                            | TokenKind::Number(_)
                            | TokenKind::TypeCast
                    )
                );
                if !attach_tight && !out.is_empty() && !out.ends_with([' ', '\n', '(', '[']) {
                    out.push(' ');
                }
                out.push('[');
            }

            TokenKind::RBracket => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push(']');
            }

            TokenKind::Comma => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push(',');

                let multiline_paren = paren_stack.last().copied().unwrap_or(false);
                if multiline_paren || (depth == 0 && in_select_list) {
                    out.push('\n');
                    push_indent(&mut out, if depth > 0 { depth } else { 1 });
                } else {
                    out.push(' ');
                }
            }

            TokenKind::LParen => {
                let is_type_cast_params = matches!(prev2, Some(TokenKind::TypeCast));
                let is_function_call = !in_create_table
                    && (is_type_cast_params
                        || matches!(prev, Some(TokenKind::Word(w)) if !config.is_keyword(&w.to_ascii_uppercase())));
                if !is_function_call && !out.is_empty() && !out.ends_with([' ', '\n', '(', '[']) {
                    out.push(' ');
                }
                out.push('(');

                let starts_multiline = (depth == 0 && in_create_table)
                    || matches!(upper_word(next).as_deref(), Some("SELECT" | "WITH"));
                paren_stack.push(starts_multiline);

                if starts_multiline {
                    out.push('\n');
                    push_indent(&mut out, paren_stack.len());
                }
                in_create_table = false;
            }

            TokenKind::RParen => {
                let was_multiline = paren_stack.pop().unwrap_or(false);
                if was_multiline {
                    ensure_newline(&mut out, paren_stack.len());
                } else {
                    while out.ends_with(' ') {
                        out.pop();
                    }
                }
                out.push(')');
            }

            TokenKind::Operator(op) => {
                let is_unary_sign = (op == "-" || op == "+")
                    && match prev {
                        None
                        | Some(
                            TokenKind::LParen
                            | TokenKind::LBracket
                            | TokenKind::Comma
                            | TokenKind::Operator(_)
                            | TokenKind::Semicolon,
                        ) => true,
                        Some(TokenKind::Word(w)) => config.is_keyword(&w.to_ascii_uppercase()),
                        _ => false,
                    };

                let is_star_wildcard =
                    op == "*" && matches!(prev, Some(TokenKind::LParen | TokenKind::Dot));

                if is_star_wildcard {
                    out.push('*');
                } else if is_unary_sign {
                    if !out.is_empty() && !out.ends_with([' ', '\n', '(', '[']) {
                        out.push(' ');
                    }
                    out.push_str(op);
                } else {
                    if !out.is_empty() && !out.ends_with([' ', '\n', '(', '[']) {
                        out.push(' ');
                    }
                    out.push_str(op);
                    if !matches!(
                        next,
                        Some(
                            TokenKind::RParen
                                | TokenKind::RBracket
                                | TokenKind::Comma
                                | TokenKind::Semicolon
                        )
                    ) {
                        out.push(' ');
                    }
                }
            }

            TokenKind::Word(word) => format_word_token(
                word,
                prev,
                next,
                &tokens[i + 1..],
                config,
                FormatWordState {
                    out: &mut out,
                    depth,
                    in_select_list: &mut in_select_list,
                    in_create_table: &mut in_create_table,
                    in_between: &mut in_between,
                    expect_join_keyword: &mut expect_join_keyword,
                    at_statement_start: &mut at_statement_start,
                },
                has_multiple_select_items,
            ),
            TokenKind::Number(text)
            | TokenKind::StringLiteral(text)
            | TokenKind::QuotedIdent(text) => {
                let prev_is_unary = matches!(
                    prev,
                    Some(TokenKind::Operator(op))
                        if (op == "-" || op == "+") && out.ends_with(op.as_str())
                );
                if !prev_is_unary
                    && !matches!(prev, Some(TokenKind::TypeCast))
                    && !out.is_empty()
                    && !out.ends_with([' ', '\n', '(', '.', '['])
                {
                    out.push(' ');
                }
                out.push_str(text);
                at_statement_start = false;
            }
        }
        i += 1;
    }
    out.trim_end().to_string()
}

fn has_multiple_select_items(rest: &[TokenKind]) -> bool {
    let mut depth = 0usize;
    for token in rest {
        match token {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => depth = depth.saturating_sub(1),
            TokenKind::Comma if depth == 0 => return true,
            TokenKind::Semicolon if depth == 0 => return false,
            TokenKind::Word(w) if depth == 0 => {
                let upper = w.to_ascii_uppercase();
                if matches!(
                    upper.as_str(),
                    "FROM" | "WHERE" | "UNION" | "INTERSECT" | "EXCEPT" | "INTO" | "RETURNING"
                ) {
                    return false;
                }
            }
            _ => {}
        }
    }
    false
}
