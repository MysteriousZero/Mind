use super::super::dialect::SqlDialectConfig;
use super::tokens::{TokenKind, ensure_newline, push_indent, upper_word};

pub(super) struct FormatWordState<'a> {
    pub out: &'a mut String,
    pub depth: usize,
    pub in_select_list: &'a mut bool,
    pub in_create_table: &'a mut bool,
    pub in_between: &'a mut bool,
    pub expect_join_keyword: &'a mut bool,
    pub at_statement_start: &'a mut bool,
}

pub(super) fn format_word_token(
    word: &str,
    prev: Option<&TokenKind>,
    next: Option<&TokenKind>,
    rest: &[TokenKind],
    config: &SqlDialectConfig,
    st: FormatWordState<'_>,
    has_multiple_select_items: fn(&[TokenKind]) -> bool,
) {
    let FormatWordState {
        out,
        depth,
        in_select_list,
        in_create_table,
        in_between,
        expect_join_keyword,
        at_statement_start,
    } = st;

    let upper = word.to_ascii_uppercase();
    let is_member_access = matches!(prev, Some(TokenKind::Dot));
    let keyword = !is_member_access && config.is_keyword(&upper);
    let rendered = if keyword { &upper } else { word };
    let next_upper = upper_word(next);

    if keyword {
        if upper == "CREATE" {
            *in_create_table =
                matches!(next_upper.as_deref(), Some("TABLE" | "TEMP" | "TEMPORARY"));
        } else if upper == "TABLE"
            && matches!(
                upper_word(prev).as_deref(),
                Some("CREATE" | "TEMP" | "TEMPORARY")
            )
        {
            *in_create_table = true;
        }

        if upper == "BETWEEN" {
            *in_between = true;
        }

        let starts_clause = depth == 0
            && !*at_statement_start
            && match upper.as_str() {
                "FROM" | "WHERE" | "GROUP" | "HAVING" | "ORDER" | "LIMIT" | "OFFSET" | "UNION"
                | "INTERSECT" | "EXCEPT" | "VALUES" | "SET" | "RETURNING" => true,
                "SELECT" => !matches!(
                    upper_word(prev).as_deref(),
                    Some("INSERT" | "INTO" | "CREATE" | "AS" | "UNION" | "ALL" | "WITH")
                ),
                "LEFT" | "RIGHT" | "INNER" | "OUTER" | "FULL" | "CROSS" => {
                    *expect_join_keyword = true;
                    true
                }
                "JOIN" => {
                    let need_break = !*expect_join_keyword;
                    *expect_join_keyword = false;
                    need_break
                }
                _ => false,
            };

        let is_create_or_replace = upper == "OR"
            && matches!(upper_word(prev).as_deref(), Some("CREATE"))
            && matches!(next_upper.as_deref(), Some("REPLACE"));

        if starts_clause {
            *in_select_list = false;
            ensure_newline(out, 0);
        } else if !is_create_or_replace && depth == 0 && (upper == "AND" || upper == "OR") {
            if upper == "AND" && *in_between {
                *in_between = false;
                if !out.is_empty() && !out.ends_with([' ', '\n', '(', '[']) {
                    out.push(' ');
                }
            } else {
                ensure_newline(out, 1);
            }
        } else if !matches!(prev, Some(TokenKind::TypeCast))
            && !out.is_empty()
            && !out.ends_with([' ', '\n', '(', '.', '['])
        {
            out.push(' ');
        }

        if upper == "SELECT" && depth == 0 {
            *in_select_list = true;
        }

        out.push_str(rendered);

        if upper == "SELECT"
            && depth == 0
            && !matches!(next_upper.as_deref(), Some("DISTINCT" | "ALL"))
        {
            if has_multiple_select_items(rest) {
                out.push('\n');
                push_indent(out, 1);
            }
        } else if matches!(upper.as_str(), "DISTINCT" | "ALL")
            && depth == 0
            && *in_select_list
            && has_multiple_select_items(rest)
        {
            out.push('\n');
            push_indent(out, 1);
        }
    } else {
        if matches!(prev, Some(TokenKind::TypeCast)) {
            // Attach casted type name directly after `::`.
        } else if (!out.is_empty() && !out.ends_with([' ', '\n', '(', '.', '[', '-', '+']))
            || (matches!(prev, Some(TokenKind::Operator(op)) if op != "-" && op != "+")
                && !out.ends_with([' ', '\n']))
        {
            out.push(' ');
        }
        out.push_str(rendered);
    }

    *at_statement_start = false;
}
