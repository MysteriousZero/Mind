use super::connection::{PgBindParam, PostgresDatabase, map_pg_error, row_to_cells};
use super::schema_reader::{quote_pg_ident, quote_pg_qualified, split_qualified_name};
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, QueryResult, RowLocator, SortDirection, TablePage, TableQuery};
use postgres::Client;
use postgres::types::ToSql;

pub(super) fn column_select_expr(col: &ColumnMetadata) -> String {
    let quoted = quote_pg_ident(&col.name);
    let lower = col.data_type.to_ascii_lowercase();
    let native_scalar = matches!(
        lower.as_str(),
        "smallint"
            | "integer"
            | "bigint"
            | "real"
            | "double precision"
            | "boolean"
            | "bytea"
            | "text"
            | "character varying"
            | "character"
            | "name"
            | "json"
            | "jsonb"
            | "uuid"
            | "oid"
    );
    if native_scalar {
        quoted
    } else {
        format!("{quoted}::text AS {quoted}")
    }
}

pub(super) fn build_pg_pk_where(
    locator: &RowLocator,
    start_param_index: usize,
) -> DbResult<(String, Vec<CellValue>)> {
    let RowLocator::PrimaryKey(pairs) = locator else {
        return Err(DbError::InvalidOperation(
            "PostgreSQL row mutations require primary-key identification.".to_string(),
        ));
    };
    if pairs.is_empty() {
        return Err(DbError::InvalidOperation(
            "Primary-key locator cannot be empty.".to_string(),
        ));
    }

    let mut clauses = Vec::with_capacity(pairs.len());
    let mut values = Vec::new();
    let mut param_idx = start_param_index;

    for (col_name, val) in pairs {
        let quoted = quote_pg_ident(col_name);
        if matches!(val, CellValue::Null) {
            clauses.push(format!("{quoted} IS NULL"));
        } else {
            clauses.push(format!("{quoted} = ${param_idx}"));
            values.push(val.clone());
            param_idx += 1;
        }
    }

    Ok((clauses.join(" AND "), values))
}

impl PostgresDatabase {
    pub(super) fn with_savepoint_or_tx<T>(
        &self,
        savepoint_name: &str,
        op: impl FnOnce(&mut Client) -> DbResult<T>,
    ) -> DbResult<T> {
        let use_savepoint = self.in_transaction();
        let mut client = self.client.lock().expect("postgres client lock");

        if use_savepoint {
            let begin_sp = format!("SAVEPOINT {savepoint_name};");
            client
                .batch_execute(&begin_sp)
                .map_err(|err| map_pg_error(&begin_sp, err))?;
        } else {
            client
                .batch_execute("BEGIN;")
                .map_err(|err| map_pg_error("BEGIN;", err))?;
        }

        match op(&mut client) {
            Ok(val) => {
                let end_sql = if use_savepoint {
                    format!("RELEASE SAVEPOINT {savepoint_name};")
                } else {
                    "COMMIT;".to_string()
                };
                client
                    .batch_execute(&end_sql)
                    .map_err(|err| map_pg_error(&end_sql, err))?;
                Ok(val)
            }
            Err(error) => {
                let abort_sql = if use_savepoint {
                    format!(
                        "ROLLBACK TO SAVEPOINT {savepoint_name}; RELEASE SAVEPOINT {savepoint_name};"
                    )
                } else {
                    "ROLLBACK;".to_string()
                };
                let _ = client.batch_execute(&abort_sql);
                Err(error)
            }
        }
    }

    pub(super) fn read_relation_detail(
        &self,
        table_name: &str,
    ) -> DbResult<(String, Vec<ColumnMetadata>)> {
        let (schema_name, rel_name) = split_qualified_name(table_name);
        let mut client = self.client.lock().expect("postgres client lock");

        let kind_sql = "
            SELECT c.relkind::text
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = $1 AND c.relname = $2
        ";
        let kind_row = client
            .query_opt(kind_sql, &[&schema_name, &rel_name])
            .map_err(|err| map_pg_error(kind_sql, err))?
            .ok_or_else(|| {
                DbError::InvalidOperation(format!("Relation not found: {table_name}"))
            })?;
        let relkind: String = kind_row.get(0);

        let col_sql = "
            SELECT
                att.attname AS column_name,
                pg_catalog.format_type(att.atttypid, att.atttypmod) AS data_type,
                att.attnotnull AS not_null,
                pg_catalog.pg_get_expr(def.adbin, def.adrelid) AS column_default,
                COALESCE(pk.pk_pos, 0) AS pk_position
            FROM pg_attribute att
            JOIN pg_class cl ON cl.oid = att.attrelid
            JOIN pg_namespace n ON n.oid = cl.relnamespace
            LEFT JOIN pg_attrdef def ON def.adrelid = cl.oid AND def.adnum = att.attnum
            LEFT JOIN LATERAL (
                SELECT idx_pos.ord::int AS pk_pos
                FROM pg_index idx
                CROSS JOIN LATERAL unnest(idx.indkey) WITH ORDINALITY AS idx_pos(attnum, ord)
                WHERE idx.indrelid = cl.oid
                  AND idx.indisprimary
                  AND idx_pos.attnum = att.attnum
                LIMIT 1
            ) pk ON TRUE
            WHERE n.nspname = $1
              AND cl.relname = $2
              AND att.attnum > 0
              AND NOT att.attisdropped
            ORDER BY att.attnum
        ";
        let col_rows = client
            .query(col_sql, &[&schema_name, &rel_name])
            .map_err(|err| map_pg_error(col_sql, err))?;

        let columns = col_rows
            .iter()
            .map(|r| ColumnMetadata {
                name: r.get(0),
                data_type: r.get(1),
                not_null: r.get(2),
                default_value: r.get(3),
                primary_key_position: r.get(4),
            })
            .collect();

        Ok((relkind, columns))
    }

    pub(super) fn read_relation_info(
        &self,
        table_name: &str,
    ) -> DbResult<(bool, Vec<ColumnMetadata>)> {
        let (relkind, columns) = self.read_relation_detail(table_name)?;
        let is_table = relkind == "r" || relkind == "p";
        Ok((is_table, columns))
    }

    pub fn fetch_table_rows(&self, query: &TableQuery) -> DbResult<TablePage> {
        let (relkind, table_columns) = self.read_relation_detail(&query.table_name)?;
        let is_table = relkind == "r" || relkind == "p";
        let qualified = quote_pg_qualified(&query.table_name);

        let mut pk_columns: Vec<&ColumnMetadata> = table_columns
            .iter()
            .filter(|col| col.primary_key_position > 0)
            .collect();
        pk_columns.sort_by_key(|col| col.primary_key_position);

        let editable = is_table && !pk_columns.is_empty();
        let read_only_reason = match relkind.as_str() {
            "m" => Some("Materialized views are read-only.".to_string()),
            "f" => Some("Foreign tables are read-only.".to_string()),
            "v" => Some("Views are read-only.".to_string()),
            _ if pk_columns.is_empty() => {
                Some("Table has no primary key; read-only in PostgreSQL.".to_string())
            }
            _ => None,
        };

        let mut where_parts: Vec<String> = Vec::new();
        let mut filter_params: Vec<CellValue> = Vec::new();
        let mut next_param = 1usize;

        if let Some(search) = query
            .search_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !table_columns.is_empty()
        {
            let param_idx = next_param;
            next_param += 1;
            filter_params.push(CellValue::Text(format!("%{search}%")));
            let search_clauses: Vec<String> = table_columns
                .iter()
                .map(|col| {
                    format!(
                        "CAST({} AS TEXT) ILIKE ${param_idx}",
                        quote_pg_ident(&col.name)
                    )
                })
                .collect();
            where_parts.push(format!("({})", search_clauses.join(" OR ")));
        }

        if let Some(filter) = query
            .filter_where
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            where_parts.push(format!("({filter})"));
        }

        let where_clause = if where_parts.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_parts.join(" AND "))
        };

        let mut client = self.client.lock().expect("postgres client lock");

        let count_sql = format!("SELECT COUNT(*)::bigint FROM {qualified}{where_clause}");
        let pg_count_params: Vec<PgBindParam<'_>> = filter_params.iter().map(PgBindParam).collect();
        let count_refs: Vec<&(dyn ToSql + Sync)> = pg_count_params
            .iter()
            .map(|p| p as &(dyn ToSql + Sync))
            .collect();
        let total_rows_i64: i64 = client
            .query_one(&count_sql, count_refs.as_slice())
            .map_err(|err| map_pg_error(&count_sql, err))?
            .get(0);
        let total_rows = total_rows_i64.max(0) as usize;

        let select_cols: Vec<String> = if table_columns.is_empty() {
            vec!["*".to_string()]
        } else {
            table_columns.iter().map(column_select_expr).collect()
        };

        let order_clause = match (query.sort_column.as_deref(), query.sort_direction) {
            (Some(col_name), Some(dir)) => {
                if !table_columns.iter().any(|c| c.name == col_name) {
                    return Err(DbError::InvalidOperation(format!(
                        "Unknown sort column: {col_name}"
                    )));
                }
                let dir_sql = match dir {
                    SortDirection::Asc => "ASC",
                    SortDirection::Desc => "DESC",
                };
                format!(" ORDER BY {} {dir_sql}", quote_pg_ident(col_name))
            }
            _ => String::new(),
        };

        let limit_param = next_param;
        let offset_param = next_param + 1;
        let data_sql = format!(
            "SELECT {} FROM {qualified}{where_clause}{order_clause} LIMIT ${limit_param} OFFSET ${offset_param}",
            select_cols.join(", ")
        );

        let mut all_params = filter_params;
        all_params.push(CellValue::Integer(query.limit as i64));
        all_params.push(CellValue::Integer(query.offset as i64));

        let stmt = client
            .prepare(&data_sql)
            .map_err(|err| map_pg_error(&data_sql, err))?;
        let cols: Vec<String> = stmt
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect();

        let pg_params: Vec<PgBindParam<'_>> = all_params.iter().map(PgBindParam).collect();
        let param_refs: Vec<&(dyn ToSql + Sync)> =
            pg_params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();

        let raw_rows = client
            .query(&stmt, param_refs.as_slice())
            .map_err(|err| map_pg_error(&data_sql, err))?;

        let pk_indices: Vec<(String, usize)> = pk_columns
            .iter()
            .filter_map(|pk| {
                cols.iter()
                    .position(|c| c == &pk.name)
                    .map(|idx| (pk.name.clone(), idx))
            })
            .collect();

        let mut rows = Vec::with_capacity(raw_rows.len());
        let mut row_locators = Vec::with_capacity(raw_rows.len());

        for raw_row in &raw_rows {
            let cells = row_to_cells(raw_row)?;
            let locator = if editable && !pk_indices.is_empty() {
                let pk_vals = pk_indices
                    .iter()
                    .map(|(name, idx)| (name.clone(), cells[*idx].clone()))
                    .collect();
                Some(RowLocator::PrimaryKey(pk_vals))
            } else {
                None
            };
            rows.push(cells);
            row_locators.push(locator);
        }

        Ok(TablePage {
            result: QueryResult {
                columns: cols,
                rows,
                affected_rows: None,
            },
            columns: table_columns,
            row_locators,
            editable,
            read_only_reason,
            total_rows,
        })
    }
}
