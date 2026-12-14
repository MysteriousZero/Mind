use std::collections::{HashMap, HashSet};

use super::lexer::{SqlToken, is_clause_boundary_word};

#[derive(Default)]
pub struct StatementScope {
    /// alias_lowercase -> table_name
    pub aliases: HashMap<String, String>,
    /// ordered distinct referenced tables/views
    pub tables: Vec<String>,
    /// CTE names defined in WITH ...
    pub cte_names: Vec<String>,
    /// CTE definitions: (cte_name, start_byte_within_statement)
    pub cte_spans: Vec<(String, usize)>,
}

fn qualify_table_name(schema_or_prefix: &str, table_name: &str) -> String {
    if matches!(
        schema_or_prefix.to_ascii_lowercase().as_str(),
        "public" | "main" | "temp"
    ) {
        table_name.to_string()
    } else {
        format!("{schema_or_prefix}.{table_name}")
    }
}

fn parse_table_and_alias(
    tokens: &[SqlToken],
    start: usize,
    typing_token_start: usize,
) -> Option<(String, Option<String>, usize)> {
    let SqlToken::Word {
        text: table_name, ..
    } = tokens.get(start)?
    else {
        return None;
    };
    if is_clause_boundary_word(&table_name.to_ascii_uppercase()) {
        return None;
    }

    let (resolved_table, after_table_idx) =
        if matches!(tokens.get(start + 1), Some(SqlToken::Dot(_)))
            && let Some(SqlToken::Word {
                text: real_table, ..
            }) = tokens.get(start + 2)
        {
            (qualify_table_name(table_name, real_table), start + 3)
        } else {
            (table_name.clone(), start + 1)
        };

    let (alias, consumed) = match tokens.get(after_table_idx) {
        Some(SqlToken::Word { text: kw, .. }) if kw.eq_ignore_ascii_case("AS") => {
            if let Some(SqlToken::Word { text: al, .. }) = tokens.get(after_table_idx + 1) {
                (Some(al.clone()), after_table_idx + 2)
            } else {
                (None, after_table_idx + 1)
            }
        }
        Some(SqlToken::Word { text: al, start })
            if *start != typing_token_start
                && !is_clause_boundary_word(&al.to_ascii_uppercase()) =>
        {
            (Some(al.clone()), after_table_idx + 1)
        }
        _ => (None, after_table_idx),
    };

    Some((resolved_table, alias, consumed))
}

pub fn extract_statement_scope(tokens: &[SqlToken], typing_token_start: usize) -> StatementScope {
    let mut scope = StatementScope::default();
    let mut seen_tables: HashSet<String> = HashSet::new();
    let mut seen_ctes: HashSet<String> = HashSet::new();

    let mut add_table_ref = |table: String, alias: Option<String>| {
        let lower_table = table.to_ascii_lowercase();
        scope.aliases.insert(lower_table.clone(), table.clone());
        if let Some((_, raw)) = lower_table.split_once('.') {
            scope
                .aliases
                .entry(raw.to_string())
                .or_insert_with(|| table.clone());
        }
        if let Some(alias_name) = alias {
            scope
                .aliases
                .insert(alias_name.to_ascii_lowercase(), table.clone());
        }
        if seen_tables.insert(lower_table) {
            scope.tables.push(table);
        }
    };

    let mut i = 0usize;
    let mut in_from_list = false;
    let mut from_paren_depth = 0usize;

    while i < tokens.len() {
        match &tokens[i] {
            SqlToken::Word { text, start } => {
                if *start == typing_token_start {
                    i += 1;
                    continue;
                }
                let upper = text.to_ascii_uppercase();

                if upper == "WITH" {
                    let mut j = i + 1;
                    if matches!(tokens.get(j), Some(SqlToken::Word { text: w, .. }) if w.eq_ignore_ascii_case("RECURSIVE"))
                    {
                        j += 1;
                    }
                    while j < tokens.len() {
                        if let Some(SqlToken::Word {
                            text: cte,
                            start: cte_start,
                        }) = tokens.get(j)
                            && matches!(tokens.get(j + 1), Some(SqlToken::Word { text: kw, .. }) if kw.eq_ignore_ascii_case("AS"))
                            && matches!(tokens.get(j + 2), Some(SqlToken::LParen(_)))
                        {
                            if seen_ctes.insert(cte.to_ascii_lowercase()) {
                                scope.cte_names.push(cte.clone());
                                scope.cte_spans.push((cte.clone(), *cte_start));
                            }
                            j += 3;
                            let mut depth = 1usize;
                            while j < tokens.len() && depth > 0 {
                                match tokens[j] {
                                    SqlToken::LParen(_) => depth += 1,
                                    SqlToken::RParen(_) => depth -= 1,
                                    _ => {}
                                }
                                j += 1;
                            }
                            if matches!(tokens.get(j), Some(SqlToken::Comma(_))) {
                                j += 1;
                                continue;
                            }
                        }
                        break;
                    }
                    i += 1;
                    continue;
                }

                let is_table_kw = matches!(upper.as_str(), "FROM" | "JOIN" | "UPDATE" | "INTO");
                if is_table_kw {
                    in_from_list = matches!(upper.as_str(), "FROM" | "JOIN");
                    from_paren_depth = 0;
                    if let Some((resolved_table, alias, consumed)) =
                        parse_table_and_alias(tokens, i + 1, typing_token_start)
                    {
                        add_table_ref(resolved_table, alias);
                        i = consumed;
                        continue;
                    }
                } else if from_paren_depth == 0
                    && matches!(
                        upper.as_str(),
                        "SELECT"
                            | "WHERE"
                            | "GROUP"
                            | "HAVING"
                            | "ORDER"
                            | "LIMIT"
                            | "OFFSET"
                            | "FETCH"
                            | "SET"
                            | "VALUES"
                            | "UNION"
                            | "INTERSECT"
                            | "EXCEPT"
                            | "RETURNING"
                    )
                {
                    in_from_list = false;
                }
            }
            SqlToken::LParen(_) if in_from_list => {
                from_paren_depth += 1;
            }
            SqlToken::Comma(_) if in_from_list && from_paren_depth == 0 => {
                if let Some((resolved_table, alias, consumed)) =
                    parse_table_and_alias(tokens, i + 1, typing_token_start)
                {
                    add_table_ref(resolved_table, alias);
                    i = consumed;
                    continue;
                }
            }
            SqlToken::RParen(_) => {
                if from_paren_depth > 0 {
                    from_paren_depth -= 1;
                } else {
                    in_from_list = false;
                }
            }
            _ => {}
        }
        i += 1;
    }

    scope
}

#[cfg(test)]
mod tests {
    use super::super::dialect::SqlDialect;
    use super::super::lexer::tokenize_sql;
    use super::extract_statement_scope;

    #[test]
    fn resolves_non_public_and_default_schema_qualified_table_aliases() {
        let sql = "SELECT i.id, u.email FROM billing.invoices AS i JOIN public.users u ON i.user_id = u.id, audit.logs l;";
        let tokens = tokenize_sql(SqlDialect::PostgreSql, sql);
        let scope = extract_statement_scope(&tokens, usize::MAX);

        assert_eq!(
            scope.aliases.get("i").map(String::as_str),
            Some("billing.invoices")
        );
        assert_eq!(scope.aliases.get("u").map(String::as_str), Some("users"));
        assert_eq!(
            scope.aliases.get("l").map(String::as_str),
            Some("audit.logs")
        );
        assert!(scope.tables.contains(&"billing.invoices".to_string()));
        assert!(scope.tables.contains(&"users".to_string()));
        assert!(scope.tables.contains(&"audit.logs".to_string()));
    }
}
