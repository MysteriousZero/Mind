mod cursor;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use super::dialect::SqlDialect;
use super::lexer::{active_statement_span_at_cursor, tokenize_sql};
use super::scope::{StatementScope, extract_statement_scope};
use crate::db::schema::{SchemaObjectType, SchemaSnapshot};
use cursor::identifier_at_cursor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefinitionTarget {
    Cte {
        name: String,
        byte_offset: usize,
    },
    Table {
        table_name: String,
    },
    Column {
        table_name: String,
        column_name: String,
    },
    Object {
        object_type: SchemaObjectType,
        name: String,
        table_name: Option<String>,
    },
}

fn find_cte<'a>(scope: &'a StatementScope, name: &str) -> Option<&'a (String, usize)> {
    scope
        .cte_spans
        .iter()
        .find(|(cte_name, _)| cte_name.eq_ignore_ascii_case(name))
}

fn resolve_table_or_object(
    name: &str,
    scope: &StatementScope,
    schema: Option<&SchemaSnapshot>,
) -> Option<DefinitionTarget> {
    let resolved_name = scope
        .aliases
        .get(&name.to_ascii_lowercase())
        .map(String::as_str)
        .unwrap_or(name);

    if let Some(snapshot) = schema {
        if let Some(table) = snapshot
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(resolved_name))
            .or_else(|| {
                (!resolved_name.contains('.')).then(|| {
                    snapshot.tables.iter().find(|t| {
                        SchemaSnapshot::split_qualified_name(&t.name)
                            .1
                            .eq_ignore_ascii_case(resolved_name)
                    })
                })?
            })
        {
            return Some(DefinitionTarget::Table {
                table_name: table.name.clone(),
            });
        }
        let matches_object = |o: &&crate::db::schema::SchemaObject, target: &str| {
            o.name.eq_ignore_ascii_case(target)
                || (matches!(
                    o.object_type,
                    SchemaObjectType::Function | SchemaObjectType::Procedure
                ) && o
                    .name
                    .split('(')
                    .next()
                    .is_some_and(|head| head.eq_ignore_ascii_case(target)))
        };
        if let Some(obj) = snapshot
            .objects
            .iter()
            .find(|o| matches_object(o, resolved_name))
            .or_else(|| {
                (!resolved_name.contains('.')).then(|| {
                    snapshot.objects.iter().find(|o| {
                        let (_, unqualified) = SchemaSnapshot::split_qualified_name(&o.name);
                        unqualified.eq_ignore_ascii_case(resolved_name)
                            || (matches!(
                                o.object_type,
                                SchemaObjectType::Function | SchemaObjectType::Procedure
                            ) && unqualified
                                .split('(')
                                .next()
                                .is_some_and(|head| head.eq_ignore_ascii_case(resolved_name)))
                    })
                })?
            })
        {
            return Some(DefinitionTarget::Object {
                object_type: obj.object_type.clone(),
                name: obj.name.clone(),
                table_name: obj.table_name.clone(),
            });
        }
    }

    None
}

fn resolve_column_on_table(
    table_name: &str,
    col_name: &str,
    schema: &SchemaSnapshot,
) -> Option<DefinitionTarget> {
    let table = schema
        .tables
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(table_name))
        .or_else(|| {
            (!table_name.contains('.')).then(|| {
                schema.tables.iter().find(|t| {
                    SchemaSnapshot::split_qualified_name(&t.name)
                        .1
                        .eq_ignore_ascii_case(table_name)
                })
            })?
        })?;
    let col = table
        .columns
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(col_name))?;
    Some(DefinitionTarget::Column {
        table_name: table.name.clone(),
        column_name: col.name.clone(),
    })
}

pub fn resolve_definition(
    dialect: SqlDialect,
    sql: &str,
    cursor_byte_offset: usize,
    schema: Option<&SchemaSnapshot>,
) -> Option<DefinitionTarget> {
    let (stmt_start, stmt, rel_cursor, cursor_blocked) =
        active_statement_span_at_cursor(dialect, sql, cursor_byte_offset);
    if cursor_blocked {
        return None;
    }

    let ident = identifier_at_cursor(dialect, stmt, rel_cursor)?;
    let tokens = tokenize_sql(dialect, stmt);
    let scope = extract_statement_scope(&tokens, usize::MAX);

    // Qualified reference: `qualifier.name`
    if let Some(ref qual) = ident.qualifier {
        if matches!(
            qual.to_ascii_lowercase().as_str(),
            "main" | "temp" | "public"
        ) && let Some(target) = resolve_table_or_object(&ident.name, &scope, schema)
        {
            return Some(target);
        }

        let qualified_object = format!("{qual}.{}", ident.name);
        if let Some(target) = resolve_table_or_object(&qualified_object, &scope, schema) {
            return Some(target);
        }

        let target_table = scope
            .aliases
            .get(&qual.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or(qual.as_str());

        if let Some(snapshot) = schema
            && let Some(col_target) = resolve_column_on_table(target_table, &ident.name, snapshot)
        {
            return Some(col_target);
        }

        // If `target_table` is a local CTE, jump to the CTE definition.
        if let Some((cte_name, rel_off)) = find_cte(&scope, target_table) {
            return Some(DefinitionTarget::Cte {
                name: cte_name.clone(),
                byte_offset: stmt_start + *rel_off,
            });
        }

        return None;
    }

    // Unqualified reference:
    // 1. Local CTE definition
    if let Some((cte_name, rel_off)) = find_cte(&scope, &ident.name)
        && ident.start != *rel_off
    {
        return Some(DefinitionTarget::Cte {
            name: cte_name.clone(),
            byte_offset: stmt_start + *rel_off,
        });
    }

    // 2. Alias -> table, or direct table/view/index/trigger in schema
    if let Some(target) = resolve_table_or_object(&ident.name, &scope, schema) {
        return Some(target);
    }

    // 3. Unqualified column on any table referenced in this statement
    if let Some(snapshot) = schema {
        for table_name in &scope.tables {
            if let Some(col_target) = resolve_column_on_table(table_name, &ident.name, snapshot) {
                return Some(col_target);
            }
        }
    }

    // 4. Fallback if cursor is already on a CTE header itself
    if let Some((cte_name, rel_off)) = find_cte(&scope, &ident.name) {
        return Some(DefinitionTarget::Cte {
            name: cte_name.clone(),
            byte_offset: stmt_start + *rel_off,
        });
    }

    None
}
