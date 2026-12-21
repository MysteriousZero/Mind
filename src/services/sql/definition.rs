use crate::db::schema::{SchemaObjectType, SchemaSnapshot};

use super::dialect::SqlDialect;
use super::lexer::{
    active_statement_span_at_cursor, is_ident_char, strip_identifier_quotes, tokenize_sql,
};
use super::scope::{StatementScope, extract_statement_scope};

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

#[derive(Debug, Clone, PartialEq, Eq)]
struct CursorIdentifier {
    qualifier: Option<String>,
    name: String,
    start: usize,
}

fn find_quoted_token_at(
    dialect: SqlDialect,
    stmt: &str,
    cursor: usize,
) -> Option<(usize, usize, String)> {
    let bytes = stmt.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();

        if b == b'-' && next == Some(b'-') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && next == Some(b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'\'' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if b == b'"' || (b == b'`' && matches!(dialect, SqlDialect::Sqlite | SqlDialect::MySql)) {
            let q = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == q {
                    if bytes.get(i + 1) == Some(&q) {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if cursor >= start && cursor <= i {
                return Some((start, i, strip_identifier_quotes(dialect, &stmt[start..i])));
            }
            continue;
        }
        if dialect == SqlDialect::Sqlite && b == b'[' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b']' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            if cursor >= start && cursor <= i {
                return Some((start, i, strip_identifier_quotes(dialect, &stmt[start..i])));
            }
            continue;
        }
        i += 1;
    }

    None
}

fn extract_qualifier_before(dialect: SqlDialect, stmt: &str, token_start: usize) -> Option<String> {
    let before = stmt[..token_start].trim_end();
    if !before.ends_with('.') {
        return None;
    }
    let before_dot = before[..before.len() - 1].trim_end();
    let last_ch = before_dot.chars().next_back()?;

    if last_ch == '"'
        || (last_ch == '`' && matches!(dialect, SqlDialect::Sqlite | SqlDialect::MySql))
        || (last_ch == ']' && dialect == SqlDialect::Sqlite)
    {
        let open_ch = if last_ch == ']' { '[' } else { last_ch };
        let open_idx = before_dot[..before_dot.len() - last_ch.len_utf8()].rfind(open_ch)?;
        return Some(strip_identifier_quotes(dialect, &before_dot[open_idx..]));
    }

    if is_ident_char(last_ch) {
        let mut q_start = before_dot.len();
        while q_start > 0 {
            let ch = before_dot[..q_start].chars().next_back().unwrap();
            if is_ident_char(ch) {
                q_start -= ch.len_utf8();
            } else {
                break;
            }
        }
        return Some(before_dot[q_start..].to_string());
    }

    None
}

fn identifier_at_cursor(
    dialect: SqlDialect,
    stmt: &str,
    rel_cursor: usize,
) -> Option<CursorIdentifier> {
    if let Some((start, _end, name)) = find_quoted_token_at(dialect, stmt, rel_cursor) {
        if name.is_empty() {
            return None;
        }
        let qualifier = extract_qualifier_before(dialect, stmt, start);
        return Some(CursorIdentifier {
            qualifier,
            name,
            start,
        });
    }

    // Bare identifier spanning `rel_cursor` (either character under cursor or immediately left).
    let mut start = rel_cursor.min(stmt.len());
    let mut end = start;

    let left_is_ident = start > 0 && stmt[..start].chars().next_back().is_some_and(is_ident_char);
    let right_is_ident = end < stmt.len() && stmt[end..].chars().next().is_some_and(is_ident_char);

    if !left_is_ident && !right_is_ident {
        return None;
    }

    while start > 0 {
        let ch = stmt[..start].chars().next_back().unwrap();
        if is_ident_char(ch) {
            start -= ch.len_utf8();
        } else {
            break;
        }
    }
    while end < stmt.len() {
        let ch = stmt[end..].chars().next().unwrap();
        if is_ident_char(ch) {
            end += ch.len_utf8();
        } else {
            break;
        }
    }

    let name = stmt[start..end].to_string();
    if name.is_empty() {
        return None;
    }
    let qualifier = extract_qualifier_before(dialect, stmt, start);
    Some(CursorIdentifier {
        qualifier,
        name,
        start,
    })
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
        {
            return Some(DefinitionTarget::Table {
                table_name: table.name.clone(),
            });
        }
        if let Some(obj) = snapshot.objects.iter().find(|o| {
            o.name.eq_ignore_ascii_case(resolved_name)
                || (matches!(
                    o.object_type,
                    SchemaObjectType::Function | SchemaObjectType::Procedure
                ) && o
                    .name
                    .split('(')
                    .next()
                    .is_some_and(|head| head.eq_ignore_ascii_case(resolved_name)))
        }) {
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
        .find(|t| t.name.eq_ignore_ascii_case(table_name))?;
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

#[cfg(test)]
mod tests {
    use super::super::dialect::SqlDialect;
    use super::{DefinitionTarget, resolve_definition};
    use crate::db::metadata::ColumnMetadata;
    use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};

    fn sample_schema() -> SchemaSnapshot {
        SchemaSnapshot {
            schemas: vec![],
            objects: vec![
                SchemaObject {
                    name: "customers".to_string(),
                    object_type: SchemaObjectType::Table,
                    table_name: Some("customers".to_string()),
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
                    name: "vip_customers".to_string(),
                    object_type: SchemaObjectType::View,
                    table_name: Some("vip_customers".to_string()),
                    detail: None,
                    sql: None,
                },
            ],
            tables: vec![
                TableSchema {
                    name: "customers".to_string(),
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
    fn resolves_local_cte_definition_offset() {
        let schema = sample_schema();
        let sql = "WITH recent_orders AS (SELECT * FROM orders) SELECT * FROM recent_orders;";
        let def_pos = sql.find("recent_orders").unwrap();
        let use_pos = sql.rfind("recent_orders").unwrap() + 3;

        assert_eq!(
            resolve_definition(SqlDialect::Sqlite, sql, use_pos, Some(&schema)),
            Some(DefinitionTarget::Cte {
                name: "recent_orders".to_string(),
                byte_offset: def_pos,
            })
        );
    }

    #[test]
    fn resolves_tables_views_aliases_and_qualified_columns() {
        let schema = sample_schema();
        let sql =
            "SELECT c.email, total_cents FROM customers AS c JOIN vip_customers v ON c.id = v.id;";

        let email_pos = sql.find("email").unwrap() + 2;
        assert_eq!(
            resolve_definition(SqlDialect::Sqlite, sql, email_pos, Some(&schema)),
            Some(DefinitionTarget::Column {
                table_name: "customers".to_string(),
                column_name: "email".to_string(),
            })
        );

        let total_pos = sql.find("total_cents").unwrap();
        assert_eq!(
            resolve_definition(SqlDialect::Sqlite, sql, total_pos, Some(&schema)),
            None
        );

        let sql_with_orders =
            "SELECT total_cents FROM orders JOIN customers c ON c.id = orders.order_id;";
        let col_pos = sql_with_orders.find("total_cents").unwrap() + 4;
        assert_eq!(
            resolve_definition(SqlDialect::Sqlite, sql_with_orders, col_pos, Some(&schema)),
            Some(DefinitionTarget::Column {
                table_name: "orders".to_string(),
                column_name: "total_cents".to_string(),
            })
        );

        let alias_pos = sql.find("c.id").unwrap();
        assert_eq!(
            resolve_definition(SqlDialect::Sqlite, sql, alias_pos, Some(&schema)),
            Some(DefinitionTarget::Table {
                table_name: "customers".to_string(),
            })
        );

        let view_pos = sql.find("vip_customers").unwrap() + 4;
        assert_eq!(
            resolve_definition(SqlDialect::Sqlite, sql, view_pos, Some(&schema)),
            Some(DefinitionTarget::Object {
                object_type: SchemaObjectType::View,
                name: "vip_customers".to_string(),
                table_name: Some("vip_customers".to_string()),
            })
        );
    }

    #[test]
    fn resolves_postgres_cast_qualified_column_and_ignores_dollar_strings() {
        let schema = sample_schema();
        let sql =
            "DO $$ SELECT c.email FROM customers c; $$;\nSELECT c.email::text FROM customers c;";
        let dollar_pos = sql.find("email").unwrap() + 2;
        assert_eq!(
            resolve_definition(SqlDialect::PostgreSql, sql, dollar_pos, Some(&schema)),
            None
        );

        let cast_pos = sql.rfind("email").unwrap() + 2;
        assert_eq!(
            resolve_definition(SqlDialect::PostgreSql, sql, cast_pos, Some(&schema)),
            Some(DefinitionTarget::Column {
                table_name: "customers".to_string(),
                column_name: "email".to_string(),
            })
        );
    }

    #[test]
    fn ignores_comments_and_string_literals() {
        let schema = sample_schema();
        let sql = "SELECT 'customers', c.email -- orders\nFROM customers c;";
        let str_pos = sql.find("'customers'").unwrap() + 3;
        let comment_pos = sql.find("orders").unwrap() + 2;

        assert_eq!(
            resolve_definition(SqlDialect::Sqlite, sql, str_pos, Some(&schema)),
            None
        );
        assert_eq!(
            resolve_definition(SqlDialect::Sqlite, sql, comment_pos, Some(&schema)),
            None
        );
    }

    #[test]
    fn mysql_resolves_backtick_qualified_identifiers() {
        let schema = sample_schema();
        let sql = "SELECT `customers`.`email` FROM `customers`;";
        let col_pos = sql.find("email").unwrap() + 1;
        assert_eq!(
            resolve_definition(SqlDialect::MySql, sql, col_pos, Some(&schema)),
            Some(DefinitionTarget::Column {
                table_name: "customers".to_string(),
                column_name: "email".to_string(),
            })
        );
    }
}
