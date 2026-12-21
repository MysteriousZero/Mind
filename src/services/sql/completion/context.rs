use super::super::dialect::SqlDialect;
use super::super::lexer::{SqlToken, is_ident_char, strip_identifier_quotes};
use super::{CompletionItem, CompletionKind};
use crate::db::metadata::ColumnMetadata;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClauseContext {
    StatementStart,
    TableTarget,
    AfterTableTarget,
    Expression,
    QualifiedColumn,
}

pub(super) const MAX_COMPLETION_ITEMS: usize = 60;

pub(super) fn extract_cursor_target(
    dialect: SqlDialect,
    stmt_before_cursor: &str,
) -> (Option<String>, String, usize) {
    let bytes = stmt_before_cursor.as_bytes();
    let len = bytes.len();

    let mut prefix_start = len;
    while prefix_start > 0 {
        let prev_char = stmt_before_cursor[..prefix_start]
            .chars()
            .next_back()
            .unwrap();
        if is_ident_char(prev_char) {
            prefix_start -= prev_char.len_utf8();
        } else {
            break;
        }
    }

    let prefix = stmt_before_cursor[prefix_start..].to_string();

    if prefix_start > 0 && bytes[prefix_start - 1] == b'.' {
        let dot_pos = prefix_start - 1;
        let before_dot = stmt_before_cursor[..dot_pos].trim_end();

        if let Some(q_char) = before_dot.chars().next_back() {
            if q_char == '"'
                || (q_char == '`' && matches!(dialect, SqlDialect::Sqlite | SqlDialect::MySql))
                || (q_char == ']' && dialect == SqlDialect::Sqlite)
            {
                let open_char = if q_char == ']' { '[' } else { q_char };
                if let Some(open_idx) =
                    before_dot[..before_dot.len() - q_char.len_utf8()].rfind(open_char)
                {
                    let qual = strip_identifier_quotes(dialect, &before_dot[open_idx..]);
                    return (Some(qual), prefix, open_idx);
                }
            } else if is_ident_char(q_char) {
                let mut qual_start = before_dot.len();
                while qual_start > 0 {
                    let ch = before_dot[..qual_start].chars().next_back().unwrap();
                    if is_ident_char(ch) {
                        qual_start -= ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let qual = before_dot[qual_start..].to_string();
                return (Some(qual), prefix, qual_start);
            }
        }
    }

    (None, prefix, prefix_start)
}

pub(super) fn infer_clause_context(
    tokens_before_target: &[SqlToken],
    has_qualifier: bool,
) -> ClauseContext {
    if has_qualifier {
        return ClauseContext::QualifiedColumn;
    }

    if tokens_before_target.is_empty() {
        return ClauseContext::StatementStart;
    }

    let mut i = tokens_before_target.len();
    while i > 0 {
        i -= 1;
        match &tokens_before_target[i] {
            SqlToken::Word { text, .. } => {
                let upper = text.to_ascii_uppercase();
                match upper.as_str() {
                    "FROM" | "JOIN" | "INTO" | "UPDATE" | "TABLE" => {
                        let has_table_already = tokens_before_target[i + 1..]
                            .last()
                            .is_some_and(|tok| matches!(tok, SqlToken::Word { .. }));
                        return if has_table_already {
                            ClauseContext::AfterTableTarget
                        } else {
                            ClauseContext::TableTarget
                        };
                    }
                    "SELECT" | "WHERE" | "ON" | "USING" | "HAVING" | "SET" | "VALUES"
                    | "RETURNING" | "AND" | "OR" | "NOT" | "CASE" | "WHEN" | "THEN" | "ELSE"
                    | "BY" | "DISTINCT" | "AS" => {
                        return ClauseContext::Expression;
                    }
                    "UNION" | "INTERSECT" | "EXCEPT" => {
                        return ClauseContext::StatementStart;
                    }
                    _ => {}
                }
            }
            SqlToken::Comma(_) => {
                let mut j = i;
                let mut depth = 0usize;
                while j > 0 {
                    j -= 1;
                    match &tokens_before_target[j] {
                        SqlToken::RParen(_) => depth += 1,
                        SqlToken::LParen(_) => {
                            if depth == 0 {
                                return ClauseContext::Expression;
                            }
                            depth -= 1;
                        }
                        SqlToken::Word { text, .. } if depth == 0 => {
                            let upper = text.to_ascii_uppercase();
                            if matches!(upper.as_str(), "FROM" | "JOIN") {
                                return ClauseContext::TableTarget;
                            }
                            if matches!(
                                upper.as_str(),
                                "SELECT" | "WHERE" | "SET" | "VALUES" | "BY" | "HAVING" | "ON"
                            ) {
                                return ClauseContext::Expression;
                            }
                        }
                        _ => {}
                    }
                }
            }
            SqlToken::LParen(_) => {
                if let Some(SqlToken::Word { text, .. }) =
                    i.checked_sub(1).and_then(|k| tokens_before_target.get(k))
                    && text.eq_ignore_ascii_case("AS")
                {
                    return ClauseContext::StatementStart;
                }
                return ClauseContext::Expression;
            }
            _ => {}
        }
    }

    ClauseContext::StatementStart
}

pub(super) fn match_score(candidate: &str, prefix: &str) -> Option<i32> {
    if prefix.is_empty() {
        return Some(0);
    }
    let cand_lower = candidate.to_ascii_lowercase();
    let pref_lower = prefix.to_ascii_lowercase();
    if cand_lower.starts_with(&pref_lower) {
        let exact_case = if candidate.starts_with(prefix) { 15 } else { 0 };
        Some(220 + exact_case - (candidate.len() as i32).min(40))
    } else if pref_lower.len() >= 2 && cand_lower.contains(&pref_lower) {
        Some(90 - (candidate.len() as i32).min(40))
    } else {
        None
    }
}

pub(super) fn format_column_detail(col: &ColumnMetadata, table_label: Option<&str>) -> String {
    let mut parts = Vec::new();
    if !col.data_type.trim().is_empty() {
        parts.push(col.data_type.trim().to_string());
    }
    if col.primary_key_position > 0 {
        parts.push("PK".to_string());
    } else if col.not_null {
        parts.push("NOT NULL".to_string());
    }
    if let Some(table) = table_label {
        parts.push(table.to_string());
    }
    if parts.is_empty() {
        "column".to_string()
    } else {
        parts.join(" · ")
    }
}

pub(super) fn push_keywords(
    candidates: &mut Vec<CompletionItem>,
    keywords: &[&str],
    prefix: &str,
    base: i32,
    detail: &str,
) {
    for kw in keywords {
        if let Some(score) = match_score(kw, prefix) {
            candidates.push(CompletionItem {
                label: (*kw).to_string(),
                insert_text: (*kw).to_string(),
                cursor_back: 0,
                detail: detail.to_string(),
                kind: CompletionKind::Keyword,
                is_primary_key: false,
                score: base + score,
            });
        }
    }
}

pub(super) fn push_tables(
    candidates: &mut Vec<CompletionItem>,
    table_kinds: &[(String, CompletionKind)],
    prefix: &str,
    table_base: i32,
    view_base: i32,
) {
    for (name, kind) in table_kinds {
        if let Some(score) = match_score(name, prefix) {
            let base = if *kind == CompletionKind::Table {
                table_base
            } else {
                view_base
            };
            candidates.push(CompletionItem {
                label: name.clone(),
                insert_text: name.clone(),
                cursor_back: 0,
                detail: if *kind == CompletionKind::View {
                    "view".to_string()
                } else {
                    "table".to_string()
                },
                kind: *kind,
                is_primary_key: false,
                score: base + score,
            });
        }
    }
}
