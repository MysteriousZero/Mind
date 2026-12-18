use super::dialect::SqlDialect;
use super::lexer::{RawLexemeKind, next_lexeme};

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    Word(String),
    Number(String),
    StringLiteral(String),
    QuotedIdent(String),
    LineComment(String),
    BlockComment(String),
    Operator(String),
    TypeCast,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Comma,
    Semicolon,
    Dot,
}

fn scan_number_literal(input: &str, start: usize) -> usize {
    let bytes = input.as_bytes();
    let mut i = start + 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
    {
        i += 1;
    }
    i
}

fn scan_operator(input: &str, start: usize) -> (String, usize) {
    let rest = &input[start..];
    for multi in [
        "->>", "#>>", "!~*", "->", "#>", "<=", ">=", "<>", "!=", "||", ":=", "@>", "<@", "~*",
        "!~", "&&",
    ] {
        if rest.starts_with(multi) {
            return (multi.to_string(), start + multi.len());
        }
    }
    let ch = rest.chars().next().unwrap();
    (ch.to_string(), start + ch.len_utf8())
}

fn tokenize(dialect: SqlDialect, input: &str) -> Vec<TokenKind> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < input.len() {
        if bytes[i].is_ascii_digit() {
            let end = scan_number_literal(input, i);
            tokens.push(TokenKind::Number(input[i..end].to_string()));
            i = end;
            continue;
        }

        let lex = next_lexeme(dialect, input, i);
        match lex.kind {
            RawLexemeKind::Whitespace => {}
            RawLexemeKind::LineComment => {
                tokens.push(TokenKind::LineComment(
                    input[lex.start..lex.end].trim_end().to_string(),
                ));
            }
            RawLexemeKind::BlockComment => {
                tokens.push(TokenKind::BlockComment(
                    input[lex.start..lex.end].to_string(),
                ));
            }
            RawLexemeKind::StringLiteral => {
                tokens.push(TokenKind::StringLiteral(
                    input[lex.start..lex.end].to_string(),
                ));
            }
            RawLexemeKind::QuotedIdent => {
                tokens.push(TokenKind::QuotedIdent(
                    input[lex.start..lex.end].to_string(),
                ));
            }
            RawLexemeKind::Word => {
                tokens.push(TokenKind::Word(input[lex.start..lex.end].to_string()));
            }
            RawLexemeKind::Dot => tokens.push(TokenKind::Dot),
            RawLexemeKind::Comma => tokens.push(TokenKind::Comma),
            RawLexemeKind::LParen => tokens.push(TokenKind::LParen),
            RawLexemeKind::RParen => tokens.push(TokenKind::RParen),
            RawLexemeKind::LBracket => tokens.push(TokenKind::LBracket),
            RawLexemeKind::RBracket => tokens.push(TokenKind::RBracket),
            RawLexemeKind::Semicolon => tokens.push(TokenKind::Semicolon),
            RawLexemeKind::TypeCast => tokens.push(TokenKind::TypeCast),
            RawLexemeKind::Punct => {
                let (op, op_end) = scan_operator(input, lex.start);
                tokens.push(TokenKind::Operator(op));
                i = op_end;
                continue;
            }
        }
        i = lex.end;
    }

    tokens
}

fn push_indent(out: &mut String, indent_level: usize) {
    for _ in 0..indent_level {
        out.push_str("    ");
    }
}

fn ensure_newline(out: &mut String, indent_level: usize) {
    while out.ends_with(' ') {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.is_empty() {
        push_indent(out, indent_level);
    }
}

fn upper_word(token: Option<&TokenKind>) -> Option<String> {
    match token {
        Some(TokenKind::Word(word)) => Some(word.to_ascii_uppercase()),
        _ => None,
    }
}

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

            TokenKind::Word(word) => {
                let upper = word.to_ascii_uppercase();
                let is_member_access = matches!(prev, Some(TokenKind::Dot));
                let keyword = !is_member_access && config.is_keyword(&upper);
                let rendered = if keyword { &upper } else { word.as_str() };

                let next_upper = upper_word(next);

                if keyword {
                    if upper == "CREATE" {
                        in_create_table =
                            matches!(next_upper.as_deref(), Some("TABLE" | "TEMP" | "TEMPORARY"));
                    } else if upper == "TABLE"
                        && matches!(
                            upper_word(prev).as_deref(),
                            Some("CREATE" | "TEMP" | "TEMPORARY")
                        )
                    {
                        in_create_table = true;
                    }

                    if upper == "BETWEEN" {
                        in_between = true;
                    }

                    let starts_clause = depth == 0
                        && !at_statement_start
                        && match upper.as_str() {
                            "FROM" | "WHERE" | "GROUP" | "HAVING" | "ORDER" | "LIMIT"
                            | "OFFSET" | "UNION" | "INTERSECT" | "EXCEPT" | "VALUES" | "SET"
                            | "RETURNING" => true,
                            "SELECT" => !matches!(
                                upper_word(prev).as_deref(),
                                Some("AS" | "UNION" | "ALL" | "INTERSECT" | "EXCEPT")
                            ),
                            "LEFT" | "RIGHT" | "FULL" | "INNER" | "CROSS" | "NATURAL" => {
                                expect_join_keyword = true;
                                true
                            }
                            "JOIN" => {
                                let need_break = !expect_join_keyword;
                                expect_join_keyword = false;
                                need_break
                            }
                            _ => false,
                        };

                    let is_create_or_replace = upper == "OR"
                        && matches!(upper_word(prev).as_deref(), Some("CREATE"))
                        && matches!(next_upper.as_deref(), Some("REPLACE"));

                    if starts_clause {
                        in_select_list = false;
                        ensure_newline(&mut out, 0);
                    } else if !is_create_or_replace
                        && depth == 0
                        && (upper == "AND" || upper == "OR")
                    {
                        if upper == "AND" && in_between {
                            in_between = false;
                            if !out.is_empty() && !out.ends_with([' ', '\n', '(', '[']) {
                                out.push(' ');
                            }
                        } else {
                            ensure_newline(&mut out, 1);
                        }
                    } else if !matches!(prev, Some(TokenKind::TypeCast))
                        && !out.is_empty()
                        && !out.ends_with([' ', '\n', '(', '.', '['])
                    {
                        out.push(' ');
                    }

                    if upper == "SELECT" && depth == 0 {
                        in_select_list = true;
                    }

                    out.push_str(rendered);

                    if upper == "SELECT"
                        && depth == 0
                        && !matches!(next_upper.as_deref(), Some("DISTINCT" | "ALL"))
                    {
                        if has_multiple_select_items(&tokens[i + 1..]) {
                            out.push('\n');
                            push_indent(&mut out, 1);
                        }
                    } else if matches!(upper.as_str(), "DISTINCT" | "ALL")
                        && depth == 0
                        && in_select_list
                        && has_multiple_select_items(&tokens[i + 1..])
                    {
                        out.push('\n');
                        push_indent(&mut out, 1);
                    }
                } else {
                    if matches!(prev, Some(TokenKind::TypeCast)) {
                        // Attach casted type name directly after `::`.
                    } else if (!out.is_empty()
                        && !out.ends_with([' ', '\n', '(', '.', '[', '-', '+']))
                        || (matches!(prev, Some(TokenKind::Operator(op)) if op != "-" && op != "+")
                            && !out.ends_with([' ', '\n']))
                    {
                        out.push(' ');
                    }
                    out.push_str(rendered);
                }

                at_statement_start = false;
            }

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

#[cfg(test)]
mod tests {
    use super::{SqlDialect, format_sql};

    #[test]
    fn preserves_postgres_range_overlap_operator() {
        let raw = "SELECT * FROM reservations WHERE reservation_period && '[2026-12-15,2026-12-20)'::tsrange;";

        let formatted = format_sql(SqlDialect::PostgreSql, raw);

        assert!(formatted.contains("reservation_period &&"));
        assert!(!formatted.contains("& &"));
    }

    #[test]
    fn formats_select_with_clauses_and_between() {
        let raw = "select id, u.name, count(*) from users u left join orders o on o.user_id = u.id where u.age between 18 and 65 and u.active = 1 order by u.id desc limit 50;";
        let expected = "\
SELECT
    id,
    u.name,
    count(*)
FROM users u
LEFT JOIN orders o ON o.user_id = u.id
WHERE u.age BETWEEN 18 AND 65
    AND u.active = 1
ORDER BY u.id DESC
LIMIT 50;";
        assert_eq!(format_sql(SqlDialect::Sqlite, raw), expected);
    }

    #[test]
    fn formats_create_table_and_preserves_strings_and_comments() {
        let raw = "create table items(id integer primary key, label text not null default 'a;b', price real); -- note";
        let expected = "\
CREATE TABLE items (
    id INTEGER PRIMARY KEY,
    label TEXT NOT NULL DEFAULT 'a;b',
    price REAL
); -- note";
        assert_eq!(format_sql(SqlDialect::Sqlite, raw), expected);
    }

    #[test]
    fn preserves_unary_minus_and_member_names() {
        let raw = "select t.select, -5 from test t where t.val >= -1.5;";
        let expected = "\
SELECT
    t.select,
    -5
FROM test t
WHERE t.val >= -1.5;";
        assert_eq!(format_sql(SqlDialect::Sqlite, raw), expected);
    }

    #[test]
    fn formats_postgres_casts_arrays_json_operators_and_nested_comments() {
        let raw = "/* outer /* inner ; */ */ select u.id::uuid, total::numeric(10, 2), tags[1], tags::text[], payload->>'kind', E'a\\'b;c' from public.\"Users\" u where u.name ilike '%pg%' order by u.id desc;";
        let expected = "\
/* outer /* inner ; */ */ SELECT
    u.id::UUID,
    total::NUMERIC(10, 2),
    tags[1],
    tags::TEXT[],
    payload ->> 'kind',
    E'a\\'b;c'
FROM public.\"Users\" u
WHERE u.name ILIKE '%pg%'
ORDER BY u.id DESC;";
        assert_eq!(format_sql(SqlDialect::PostgreSql, raw), expected);
    }

    #[test]
    fn formats_plpgsql_function_preserving_dollar_quoted_body_verbatim() {
        let body = "\
$body$
DECLARE
    v_count int := 0;
BEGIN
    -- comment; inside dollar quote
    IF NEW.status = 'paid;confirmed' THEN
        INSERT INTO audit_log(msg) VALUES ($$nested; dollar; literal$$);
    END IF;
    RETURN NEW;
END;
$body$";
        let raw = format!(
            "create or replace function public.audit_orders(p_limit int default 10) returns trigger language plpgsql as {body}; select $1::int, tags[1] from orders where ok = true;"
        );

        let formatted = format_sql(SqlDialect::PostgreSql, &raw);
        assert!(formatted.starts_with("CREATE OR REPLACE FUNCTION public.audit_orders(p_limit INT DEFAULT 10) RETURNS TRIGGER LANGUAGE plpgsql AS "));
        assert!(formatted.contains(body));
        assert!(
            formatted
                .ends_with("\n\nSELECT\n    $1::INT,\n    tags[1]\nFROM orders\nWHERE ok = TRUE;")
        );
    }
}
