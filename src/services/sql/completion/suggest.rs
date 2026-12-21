use super::super::dialect::SqlDialectConfig;
use super::super::lexer::SqlToken;
use super::super::scope::StatementScope;
use super::context::{
    ClauseContext, MAX_COMPLETION_ITEMS, format_column_detail, match_score, push_keywords,
    push_tables,
};
use super::{CompletionItem, CompletionKind, CompletionQuery};
use crate::db::metadata::ColumnMetadata;
use crate::db::schema::SchemaSnapshot;
use std::collections::{HashMap, HashSet};

pub(super) struct SuggestCtx<'a> {
    pub clause: ClauseContext,
    pub prefix: String,
    pub qualifier: Option<String>,
    pub schema: Option<&'a SchemaSnapshot>,
    pub scope: &'a StatementScope,
    pub table_lookup: &'a HashMap<String, Vec<&'a ColumnMetadata>>,
    pub table_kinds: &'a [(String, CompletionKind)],
    pub config: &'a SqlDialectConfig,
    pub tokens_before_target: &'a [SqlToken],
}

pub(super) fn build_completion_query(ctx: SuggestCtx<'_>) -> CompletionQuery {
    let SuggestCtx {
        clause,
        prefix,
        qualifier,
        schema,
        scope,
        table_lookup,
        table_kinds,
        config,
        tokens_before_target,
    } = ctx;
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
                    for (obj_name, kind) in table_kinds {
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
            push_tables(&mut candidates, table_kinds, &prefix, 460, 440);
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
                push_tables(&mut candidates, table_kinds, &prefix, 260, 250);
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
                push_tables(&mut candidates, table_kinds, &prefix, 220, 210);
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
