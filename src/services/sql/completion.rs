use std::collections::{HashMap, HashSet};

use crate::db::metadata::ColumnMetadata;
use crate::db::schema::{SchemaObjectType, SchemaSnapshot};

use super::dialect::SqlDialect;
use super::lexer::{
    SqlToken, active_statement_at_cursor, is_ident_char, strip_identifier_quotes, tokenize_sql,
};
use super::scope::extract_statement_scope;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompletionKind {
    Table,
    View,
    Column,
    Keyword,
    Function,
    Type,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    pub insert_text: String,
    pub cursor_back: usize,
    pub detail: String,
    pub kind: CompletionKind,
    pub is_primary_key: bool,
    pub score: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionQuery {
    pub prefix: String,
    pub items: Vec<CompletionItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClauseContext {
    StatementStart,
    TableTarget,
    AfterTableTarget,
    Expression,
    QualifiedColumn,
}

const MAX_COMPLETION_ITEMS: usize = 60;

fn extract_cursor_target(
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

fn infer_clause_context(tokens_before_target: &[SqlToken], has_qualifier: bool) -> ClauseContext {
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

fn match_score(candidate: &str, prefix: &str) -> Option<i32> {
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

fn format_column_detail(col: &ColumnMetadata, table_label: Option<&str>) -> String {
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

fn push_keywords(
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

fn push_tables(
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

pub fn suggest_completions(
    dialect: SqlDialect,
    sql: &str,
    cursor_byte_offset: usize,
    schema: Option<&SchemaSnapshot>,
) -> CompletionQuery {
    let (stmt, rel_cursor, cursor_blocked) =
        active_statement_at_cursor(dialect, sql, cursor_byte_offset);
    let before_cursor = &stmt[..rel_cursor];
    let (qualifier, prefix, target_start) = extract_cursor_target(dialect, before_cursor);

    if cursor_blocked {
        return CompletionQuery {
            prefix,
            items: Vec::new(),
        };
    }

    let stmt_tokens = tokenize_sql(dialect, stmt);
    let scope = extract_statement_scope(&stmt_tokens, target_start);
    let tokens_before_target = tokenize_sql(dialect, &stmt[..target_start]);
    let clause = infer_clause_context(&tokens_before_target, qualifier.is_some());

    let mut table_lookup: HashMap<String, Vec<&ColumnMetadata>> = HashMap::new();
    let mut table_kinds: Vec<(String, CompletionKind)> = Vec::new();
    let mut seen_objects: HashSet<String> = HashSet::new();

    if let Some(snapshot) = schema {
        for table in &snapshot.tables {
            table_lookup.insert(
                table.name.to_ascii_lowercase(),
                table.columns.iter().collect(),
            );
            if seen_objects.insert(table.name.to_ascii_lowercase()) {
                table_kinds.push((table.name.clone(), CompletionKind::Table));
            }
        }
        for obj in &snapshot.objects {
            if matches!(
                obj.object_type,
                SchemaObjectType::Table
                    | SchemaObjectType::ForeignTable
                    | SchemaObjectType::View
                    | SchemaObjectType::MaterializedView
            ) && seen_objects.insert(obj.name.to_ascii_lowercase())
            {
                let kind = if matches!(
                    obj.object_type,
                    SchemaObjectType::View | SchemaObjectType::MaterializedView
                ) {
                    CompletionKind::View
                } else {
                    CompletionKind::Table
                };
                table_kinds.push((obj.name.clone(), kind));
            }
        }
    }

    for cte in &scope.cte_names {
        if seen_objects.insert(cte.to_ascii_lowercase()) {
            table_kinds.push((cte.clone(), CompletionKind::View));
        }
    }

    let config = dialect.config();
    let mut candidates: Vec<CompletionItem> = Vec::new();
    let after_type_cast = tokens_before_target
        .last()
        .is_some_and(|t| matches!(t, SqlToken::TypeCast(_)));

    match clause {
        ClauseContext::QualifiedColumn => {
            if let Some(qual) = qualifier {
                let qual_lower = qual.to_ascii_lowercase();
                let resolved_table = scope
                    .aliases
                    .get(&qual_lower)
                    .map(|t| t.to_ascii_lowercase())
                    .unwrap_or_else(|| qual_lower.clone());

                if let Some(cols) = table_lookup.get(&resolved_table) {
                    for col in cols {
                        if let Some(score) = match_score(&col.name, &prefix) {
                            candidates.push(CompletionItem {
                                label: col.name.clone(),
                                insert_text: col.name.clone(),
                                cursor_back: 0,
                                detail: format_column_detail(col, None),
                                kind: CompletionKind::Column,
                                is_primary_key: col.primary_key_position > 0,
                                score: 500 + score,
                            });
                        }
                    }
                } else if let Some(snapshot) = schema {
                    let schema_prefix = format!("{qual_lower}.");
                    for (obj_name, kind) in &table_kinds {
                        let obj_lower = obj_name.to_ascii_lowercase();
                        let raw_name = if qual_lower == "public" && !obj_name.contains('.') {
                            Some(obj_name.as_str())
                        } else if obj_lower.starts_with(&schema_prefix) {
                            Some(&obj_name[qual.len() + 1..])
                        } else {
                            None
                        };
                        if let Some(raw) = raw_name
                            && let Some(score) = match_score(raw, &prefix)
                        {
                            candidates.push(CompletionItem {
                                label: raw.to_string(),
                                insert_text: raw.to_string(),
                                cursor_back: 0,
                                detail: if *kind == CompletionKind::View {
                                    format!("view ({qual})")
                                } else {
                                    format!("table ({qual})")
                                },
                                kind: *kind,
                                is_primary_key: false,
                                score: 460 + score,
                            });
                        }
                    }

                    for custom_type in &snapshot.types {
                        if custom_type.schema_name.eq_ignore_ascii_case(&qual)
                            && let Some(score) = match_score(&custom_type.raw_name, &prefix)
                        {
                            candidates.push(CompletionItem {
                                label: custom_type.raw_name.clone(),
                                insert_text: custom_type.raw_name.clone(),
                                cursor_back: 0,
                                detail: custom_type
                                    .detail
                                    .clone()
                                    .unwrap_or_else(|| "type".to_string()),
                                kind: CompletionKind::Type,
                                is_primary_key: false,
                                score: 470 + score,
                            });
                        }
                    }
                }
            }
        }
        ClauseContext::TableTarget => {
            push_tables(&mut candidates, &table_kinds, &prefix, 460, 440);
            if !prefix.is_empty() {
                push_keywords(&mut candidates, config.keywords, &prefix, 120, "keyword");
            }
        }
        ClauseContext::AfterTableTarget => {
            push_keywords(
                &mut candidates,
                config.post_table_clauses,
                &prefix,
                480,
                "clause",
            );
            if !prefix.is_empty() {
                push_keywords(&mut candidates, config.keywords, &prefix, 200, "keyword");
            }
        }
        ClauseContext::Expression => {
            let mut scoped_lower = HashSet::new();
            for table_name in &scope.tables {
                let lower = table_name.to_ascii_lowercase();
                scoped_lower.insert(lower.clone());
                if let Some(cols) = table_lookup.get(&lower) {
                    for col in cols {
                        if let Some(score) = match_score(&col.name, &prefix) {
                            candidates.push(CompletionItem {
                                label: col.name.clone(),
                                insert_text: col.name.clone(),
                                cursor_back: 0,
                                detail: format_column_detail(col, Some(table_name)),
                                kind: CompletionKind::Column,
                                is_primary_key: col.primary_key_position > 0,
                                score: 480 + score,
                            });
                        }
                    }
                }
            }

            for (alias_lower, target_table) in &scope.aliases {
                let display_name = if alias_lower == &target_table.to_ascii_lowercase() {
                    target_table.clone()
                } else {
                    alias_lower.clone()
                };
                if let Some(score) = match_score(&display_name, &prefix) {
                    candidates.push(CompletionItem {
                        label: display_name.clone(),
                        insert_text: display_name,
                        cursor_back: 0,
                        detail: format!("table ({target_table})"),
                        kind: CompletionKind::Table,
                        is_primary_key: false,
                        score: 390 + score,
                    });
                }
            }

            if !prefix.is_empty() {
                push_tables(&mut candidates, &table_kinds, &prefix, 260, 250);
                if let Some(snapshot) = schema {
                    for table in &snapshot.tables {
                        if scoped_lower.contains(&table.name.to_ascii_lowercase()) {
                            continue;
                        }
                        for col in &table.columns {
                            if let Some(score) = match_score(&col.name, &prefix) {
                                candidates.push(CompletionItem {
                                    label: col.name.clone(),
                                    insert_text: col.name.clone(),
                                    cursor_back: 0,
                                    detail: format_column_detail(col, Some(&table.name)),
                                    kind: CompletionKind::Column,
                                    is_primary_key: col.primary_key_position > 0,
                                    score: 240 + score,
                                });
                            }
                        }
                    }
                }
            }

            for func in config.functions {
                if let Some(score) = match_score(func.name, &prefix) {
                    candidates.push(CompletionItem {
                        label: func.name.to_string(),
                        insert_text: func.insert_text.to_string(),
                        cursor_back: func.cursor_back,
                        detail: func.signature.to_string(),
                        kind: CompletionKind::Function,
                        is_primary_key: false,
                        score: 220 + score,
                    });
                }
            }

            if let Some(snapshot) = schema {
                let type_base = if after_type_cast { 500 } else { 250 };
                for custom_type in &snapshot.types {
                    if let Some(score) = match_score(&custom_type.name, &prefix) {
                        candidates.push(CompletionItem {
                            label: custom_type.name.clone(),
                            insert_text: custom_type.name.clone(),
                            cursor_back: 0,
                            detail: custom_type
                                .detail
                                .clone()
                                .unwrap_or_else(|| "type".to_string()),
                            kind: CompletionKind::Type,
                            is_primary_key: false,
                            score: type_base + score,
                        });
                    }
                }
            }

            push_keywords(&mut candidates, config.keywords, &prefix, 180, "keyword");
        }
        ClauseContext::StatementStart => {
            let keywords = if prefix.is_empty() {
                config.statement_start_keywords
            } else {
                config.keywords
            };
            push_keywords(&mut candidates, keywords, &prefix, 300, "keyword");
            if !prefix.is_empty() {
                push_tables(&mut candidates, &table_kinds, &prefix, 220, 210);
            }
        }
    }

    let mut best_by_key: HashMap<(CompletionKind, String), CompletionItem> = HashMap::new();
    for item in candidates {
        let key = (item.kind, item.label.to_ascii_lowercase());
        match best_by_key.get(&key) {
            Some(existing) if existing.score >= item.score => {}
            _ => {
                best_by_key.insert(key, item);
            }
        }
    }

    let mut items: Vec<CompletionItem> = best_by_key.into_values().collect();
    items.sort_by(|a, b| {
        b.score.cmp(&a.score).then_with(|| {
            a.label
                .to_ascii_lowercase()
                .cmp(&b.label.to_ascii_lowercase())
        })
    });
    items.truncate(MAX_COMPLETION_ITEMS);

    CompletionQuery { prefix, items }
}

#[cfg(test)]
mod tests {
    use super::super::dialect::SqlDialect;
    use super::{CompletionKind, suggest_completions};
    use crate::db::metadata::ColumnMetadata;
    use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};

    fn sample_schema() -> SchemaSnapshot {
        SchemaSnapshot {
            schemas: vec![],
            objects: vec![
                SchemaObject {
                    name: "users".to_string(),
                    object_type: SchemaObjectType::Table,
                    table_name: Some("users".to_string()),
                    detail: None,
                    sql: None,
                },
                SchemaObject {
                    name: "orders".to_string(),
                    object_type: SchemaObjectType::Table,
                    table_name: Some("orders".to_string()),
                    detail: None,
                    sql: None,
                },
                SchemaObject {
                    name: "active_users".to_string(),
                    object_type: SchemaObjectType::View,
                    table_name: Some("active_users".to_string()),
                    detail: None,
                    sql: None,
                },
            ],
            tables: vec![
                TableSchema {
                    name: "users".to_string(),
                    columns: vec![
                        ColumnMetadata {
                            name: "id".to_string(),
                            data_type: "INTEGER".to_string(),
                            not_null: true,
                            default_value: None,
                            primary_key_position: 1,
                        },
                        ColumnMetadata {
                            name: "email".to_string(),
                            data_type: "TEXT".to_string(),
                            not_null: true,
                            default_value: None,
                            primary_key_position: 0,
                        },
                    ],
                    foreign_keys: vec![],
                },
                TableSchema {
                    name: "orders".to_string(),
                    columns: vec![
                        ColumnMetadata {
                            name: "order_id".to_string(),
                            data_type: "INTEGER".to_string(),
                            not_null: true,
                            default_value: None,
                            primary_key_position: 1,
                        },
                        ColumnMetadata {
                            name: "total_cents".to_string(),
                            data_type: "INTEGER".to_string(),
                            not_null: false,
                            default_value: None,
                            primary_key_position: 0,
                        },
                    ],
                    foreign_keys: vec![],
                },
            ],
            types: vec![],
        }
    }

    #[test]
    fn suggests_tables_and_views_after_from() {
        let schema = sample_schema();
        let sql = "SELECT * FROM ";
        let res = suggest_completions(SqlDialect::Sqlite, sql, sql.len(), Some(&schema));
        let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"users"));
        assert!(labels.contains(&"orders"));
        assert!(labels.contains(&"active_users"));
        assert_eq!(res.items[0].kind, CompletionKind::Table);
    }

    #[test]
    fn suggests_columns_for_qualified_table_alias_even_when_from_follows_cursor() {
        let schema = sample_schema();
        let sql = "SELECT u. FROM users AS u JOIN orders o ON o.order_id = u.id";
        let cursor = "SELECT u.".len();
        let res = suggest_completions(SqlDialect::Sqlite, sql, cursor, Some(&schema));
        let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, vec!["email", "id"]);
        assert!(
            res.items
                .iter()
                .any(|i| i.label == "id" && i.is_primary_key)
        );
    }

    #[test]
    fn ranks_in_scope_columns_above_keywords_and_functions_in_where() {
        let schema = sample_schema();
        let sql = "SELECT * FROM orders WHERE tot";
        let res = suggest_completions(SqlDialect::Sqlite, sql, sql.len(), Some(&schema));
        assert_eq!(res.items[0].label, "total_cents");
        assert_eq!(res.items[0].kind, CompletionKind::Column);
        assert!(
            res.items
                .iter()
                .any(|i| i.label == "TOTAL" && i.kind == CompletionKind::Function)
        );
    }

    #[test]
    fn ignores_cursor_inside_comments_and_string_literals() {
        let schema = sample_schema();
        let in_str = "SELECT * FROM users WHERE email = 'us";
        assert!(
            suggest_completions(SqlDialect::Sqlite, in_str, in_str.len(), Some(&schema))
                .items
                .is_empty()
        );

        let in_comment = "SELECT * FROM -- us";
        assert!(
            suggest_completions(
                SqlDialect::Sqlite,
                in_comment,
                in_comment.len(),
                Some(&schema)
            )
            .items
            .is_empty()
        );
    }

    #[test]
    fn ignores_cursor_inside_postgres_dollar_quotes() {
        let schema = sample_schema();
        let sql = "DO $$ BEGIN SELECT * FROM us";
        assert!(
            suggest_completions(SqlDialect::PostgreSql, sql, sql.len(), Some(&schema))
                .items
                .is_empty()
        );
    }

    #[test]
    fn suggests_statement_start_keywords() {
        let schema = sample_schema();
        let sql = "sel";
        let res = suggest_completions(SqlDialect::Sqlite, sql, sql.len(), Some(&schema));
        assert_eq!(res.items[0].label, "SELECT");
        assert_eq!(res.items[0].kind, CompletionKind::Keyword);
    }

    #[test]
    fn suggests_clause_keywords_after_from_table() {
        let schema = sample_schema();
        let sql = "SELECT * FROM orders wh";
        let res = suggest_completions(SqlDialect::Sqlite, sql, sql.len(), Some(&schema));
        assert_eq!(res.items[0].label, "WHERE");
        assert_eq!(res.items[0].kind, CompletionKind::Keyword);
    }

    #[test]
    fn suggests_dialect_specific_keywords_and_functions() {
        let schema = sample_schema();

        let pg_kw = suggest_completions(
            SqlDialect::PostgreSql,
            "SELECT * FROM users WHERE name il",
            "SELECT * FROM users WHERE name il".len(),
            Some(&schema),
        );
        assert!(
            pg_kw
                .items
                .iter()
                .any(|i| i.label == "ILIKE" && i.kind == CompletionKind::Keyword)
        );
        assert!(pg_kw.items.iter().all(|i| i.label != "GLOB"));

        let pg_fn = suggest_completions(
            SqlDialect::PostgreSql,
            "SELECT jsonb_",
            "SELECT jsonb_".len(),
            Some(&schema),
        );
        assert!(
            pg_fn
                .items
                .iter()
                .any(|i| i.label == "JSONB_BUILD_OBJECT" && i.kind == CompletionKind::Function)
        );

        let sqlite_kw = suggest_completions(SqlDialect::Sqlite, "pra", "pra".len(), Some(&schema));
        assert!(
            sqlite_kw
                .items
                .iter()
                .any(|i| i.label == "PRAGMA" && i.kind == CompletionKind::Keyword)
        );

        let pg_no_pragma =
            suggest_completions(SqlDialect::PostgreSql, "pra", "pra".len(), Some(&schema));
        assert!(pg_no_pragma.items.iter().all(|i| i.label != "PRAGMA"));
    }

    #[test]
    fn suggests_non_public_schema_aliases_type_aliases_and_custom_types() {
        use crate::db::schema::{CustomTypeKind, CustomTypeSchema};

        let mut schema = sample_schema();
        schema.schemas = vec!["public".to_string(), "billing".to_string()];
        schema.tables.push(TableSchema {
            name: "billing.invoices".to_string(),
            columns: vec![ColumnMetadata {
                name: "invoice_total".to_string(),
                data_type: "numeric".to_string(),
                not_null: true,
                default_value: None,
                primary_key_position: 1,
            }],
            foreign_keys: vec![],
        });
        schema.types = vec![
            CustomTypeSchema {
                name: "order_status".to_string(),
                schema_name: "public".to_string(),
                raw_name: "order_status".to_string(),
                kind: CustomTypeKind::Enum,
                enum_values: vec!["pending".to_string(), "paid".to_string()],
                detail: Some("enum".to_string()),
                sql: None,
            },
            CustomTypeSchema {
                name: "billing.currency".to_string(),
                schema_name: "billing".to_string(),
                raw_name: "currency".to_string(),
                kind: CustomTypeKind::Domain,
                enum_values: vec![],
                detail: Some("domain (text)".to_string()),
                sql: None,
            },
        ];

        let alias_sql = "SELECT i.inv FROM billing.invoices AS i;";
        let alias_cursor = alias_sql.find("inv").unwrap() + 3;
        let alias_res = suggest_completions(
            SqlDialect::PostgreSql,
            alias_sql,
            alias_cursor,
            Some(&schema),
        );
        assert!(
            alias_res
                .items
                .iter()
                .any(|i| i.label == "invoice_total" && i.kind == CompletionKind::Column)
        );

        let cast_sql = "SELECT id::ord";
        let cast_res = suggest_completions(
            SqlDialect::PostgreSql,
            cast_sql,
            cast_sql.len(),
            Some(&schema),
        );
        assert_eq!(cast_res.items[0].label, "order_status");
        assert_eq!(cast_res.items[0].kind, CompletionKind::Type);

        let domain_sql = "SELECT id::billing.curr";
        let domain_res = suggest_completions(
            SqlDialect::PostgreSql,
            domain_sql,
            domain_sql.len(),
            Some(&schema),
        );
        assert!(
            domain_res
                .items
                .iter()
                .any(|i| i.label == "currency" && i.kind == CompletionKind::Type)
        );

        let type_alias_sql = "SELECT id::int";
        let type_alias_res = suggest_completions(
            SqlDialect::PostgreSql,
            type_alias_sql,
            type_alias_sql.len(),
            Some(&schema),
        );
        assert!(
            type_alias_res
                .items
                .iter()
                .any(|i| i.label == "INT4" && i.kind == CompletionKind::Keyword)
        );
    }

    #[test]
    fn mysql_completes_backtick_qualified_columns_and_functions() {
        let schema = sample_schema();
        let sql = "SELECT `users`. FROM users";
        let cursor = "SELECT `users`.".len();
        let res = suggest_completions(SqlDialect::MySql, sql, cursor, Some(&schema));
        assert!(
            res.items
                .iter()
                .any(|i| i.label == "email" && i.kind == CompletionKind::Column)
        );

        let fn_res = suggest_completions(SqlDialect::MySql, "SELECT ifn", 10, Some(&schema));
        assert!(
            fn_res
                .items
                .iter()
                .any(|i| i.label == "IFNULL" && i.kind == CompletionKind::Function)
        );
    }
}
