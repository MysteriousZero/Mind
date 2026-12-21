mod context;
mod suggest;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use super::dialect::SqlDialect;
use super::lexer::{active_statement_at_cursor, tokenize_sql};
use super::scope::extract_statement_scope;
use crate::db::metadata::ColumnMetadata;
use crate::db::schema::{SchemaObjectType, SchemaSnapshot};
use context::{extract_cursor_target, infer_clause_context};
use std::collections::{HashMap, HashSet};
use suggest::{SuggestCtx, build_completion_query};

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
    build_completion_query(SuggestCtx {
        clause,
        prefix,
        qualifier,
        schema,
        scope: &scope,
        table_lookup: &table_lookup,
        table_kinds: &table_kinds,
        config,
        tokens_before_target: &tokens_before_target,
    })
}
