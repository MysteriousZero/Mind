use super::connection::{
    MySqlDatabase, map_mysql_error, query_with_conn, row_i32, row_opt_string, row_string,
};
use super::schema_reader::{quote_mysql_ident, quote_mysql_qualified, split_mysql_table_name};
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator, SortDirection, TablePage, TableQuery};
use mysql::prelude::Queryable;
use mysql::{Conn, Row};
use std::collections::HashMap;

pub(super) fn read_relation_info(
    conn: &mut Conn,
    table_name: &str,
) -> DbResult<(bool, Vec<ColumnMetadata>)> {
    let (schema_opt, plain_name) = split_mysql_table_name(table_name);
    let table_type: Option<String> = conn
        .exec_first(
            "SELECT table_type
             FROM information_schema.tables
             WHERE table_schema = COALESCE(?, DATABASE())
               AND table_name = ?",
            (schema_opt, plain_name),
        )
        .map_err(|e| map_mysql_error("read relation metadata", e))?;

    let Some(table_type) = table_type else {
        return Err(DbError::InvalidOperation(format!(
            "Table or view '{table_name}' was not found."
        )));
    };
    let is_table = table_type != "VIEW";

    let pk_rows: Vec<Row> = conn
        .exec(
            "SELECT column_name, ordinal_position
             FROM information_schema.key_column_usage
             WHERE table_schema = COALESCE(?, DATABASE())
               AND table_name = ?
               AND constraint_name = 'PRIMARY'
             ORDER BY ordinal_position",
            (schema_opt, plain_name),
        )
        .map_err(|e| map_mysql_error("load table primary keys", e))?;
    let mut pk_positions: HashMap<String, i32> = HashMap::new();
    for r in &pk_rows {
        pk_positions.insert(row_string(r, 0), row_i32(r, 1));
    }

    let rows: Vec<Row> = conn
        .exec(
            "SELECT column_name, column_type, is_nullable, column_default
             FROM information_schema.columns
             WHERE table_schema = COALESCE(?, DATABASE())
               AND table_name = ?
             ORDER BY ordinal_position",
            (schema_opt, plain_name),
        )
        .map_err(|e| map_mysql_error("load table columns", e))?;

    let columns = rows
        .iter()
        .map(|r| {
            let name = row_string(r, 0);
            let primary_key_position = pk_positions.get(&name).copied().unwrap_or(0);
            ColumnMetadata {
                name,
                data_type: row_string(r, 1),
                not_null: row_string(r, 2) == "NO",
                default_value: row_opt_string(r, 3),
                primary_key_position,
            }
        })
        .collect();

    Ok((is_table, columns))
}

pub(super) fn build_mysql_pk_where(locator: &RowLocator) -> DbResult<(String, Vec<CellValue>)> {
    let RowLocator::PrimaryKey(pairs) = locator else {
        return Err(DbError::InvalidOperation(
            "MySQL row mutations require primary-key identification.".into(),
        ));
    };
    if pairs.is_empty() {
        return Err(DbError::InvalidOperation(
            "MySQL row mutations require at least one primary-key column.".into(),
        ));
    }
    let mut clauses = Vec::with_capacity(pairs.len());
    let mut values = Vec::with_capacity(pairs.len());
    for (name, val) in pairs {
        if matches!(val, CellValue::Null) {
            clauses.push(format!("{} IS NULL", quote_mysql_ident(name)));
        } else {
            clauses.push(format!("{} = ?", quote_mysql_ident(name)));
            values.push(val.clone());
        }
    }
    Ok((clauses.join(" AND "), values))
}

impl MySqlDatabase {
    pub fn fetch_table_rows(&self, query: &TableQuery) -> DbResult<TablePage> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let (is_table, columns) = read_relation_info(&mut conn, &query.table_name)?;
        let table = quote_mysql_qualified(&query.table_name);
        let mut where_parts = Vec::new();
        let mut params = Vec::new();

        if let Some(search) = query
            .search_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !columns.is_empty()
        {
            where_parts.push(format!(
                "CONCAT_WS(' ', {}) LIKE ?",
                columns
                    .iter()
                    .map(|c| format!("CAST({} AS CHAR)", quote_mysql_ident(&c.name)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            params.push(CellValue::Text(format!("%{search}%")));
        }
        if let Some(filter) = query
            .filter_where
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            where_parts.push(format!("({filter})"));
        }

        let where_sql = if where_parts.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_parts.join(" AND "))
        };

        let count_res = query_with_conn(
            &mut conn,
            &format!("SELECT COUNT(*) FROM {table}{where_sql}"),
            &params,
        )?;
        let total_rows = count_res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| match v {
                CellValue::Integer(n) => usize::try_from(*n).ok(),
                other => other.display_text().parse::<usize>().ok(),
            })
            .unwrap_or(0);

        let sort_sql = query
            .sort_column
            .as_deref()
            .filter(|s| columns.iter().any(|c| c.name == *s))
            .map(|s| {
                let dir = if query.sort_direction == Some(SortDirection::Desc) {
                    "DESC"
                } else {
                    "ASC"
                };
                format!(" ORDER BY {} {dir}", quote_mysql_ident(s))
            })
            .unwrap_or_default();

        let sql = format!(
            "SELECT * FROM {table}{where_sql}{sort_sql} LIMIT {} OFFSET {}",
            query.limit, query.offset
        );
        let result = query_with_conn(&mut conn, &sql, &params)?;

        let mut pk: Vec<ColumnMetadata> = columns
            .iter()
            .filter(|c| c.primary_key_position > 0)
            .cloned()
            .collect();
        pk.sort_by_key(|c| c.primary_key_position);

        let editable = is_table && !pk.is_empty();
        let read_only_reason = if !is_table {
            Some("Views are read-only.".into())
        } else if pk.is_empty() {
            Some("Table has no primary key; read-only in MySQL.".into())
        } else {
            None
        };

        let locators = if editable {
            result
                .rows
                .iter()
                .map(|row| {
                    let pairs = pk
                        .iter()
                        .filter_map(|c| {
                            result
                                .columns
                                .iter()
                                .position(|name| name == &c.name)
                                .map(|i| (c.name.clone(), row[i].clone()))
                        })
                        .collect();
                    Some(RowLocator::PrimaryKey(pairs))
                })
                .collect()
        } else {
            vec![None; result.rows.len()]
        };

        Ok(TablePage {
            result,
            total_rows,
            editable,
            columns,
            row_locators: locators,
            read_only_reason,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_mysql_primary_key_where_clause() {
        let loc = RowLocator::PrimaryKey(vec![
            ("tenant_id".into(), CellValue::Integer(42)),
            ("deleted_at".into(), CellValue::Null),
        ]);
        let (where_sql, params) = build_mysql_pk_where(&loc).unwrap();
        assert_eq!(where_sql, "`tenant_id` = ? AND `deleted_at` IS NULL");
        assert_eq!(params, vec![CellValue::Integer(42)]);

        assert!(build_mysql_pk_where(&RowLocator::RowId(1)).is_err());
        assert!(build_mysql_pk_where(&RowLocator::PrimaryKey(vec![])).is_err());
    }
}
