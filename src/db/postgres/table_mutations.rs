use super::connection::{PgBindParam, PostgresDatabase, map_pg_error, row_to_cells};
use super::schema_reader::{quote_pg_ident, quote_pg_qualified};
use super::table_ops::{build_pg_pk_where, column_select_expr};
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator};
use postgres::types::ToSql;

impl PostgresDatabase {
    pub fn update_table_cell(
        &self,
        table_name: &str,
        locator: &RowLocator,
        column_name: &str,
        new_value: &CellValue,
    ) -> DbResult<(Vec<CellValue>, RowLocator)> {
        let (is_table, table_columns) = self.read_relation_info(table_name)?;
        if !is_table {
            return Err(DbError::InvalidOperation(
                "Views are read-only.".to_string(),
            ));
        }
        if !table_columns.iter().any(|c| c.name == column_name) {
            return Err(DbError::InvalidOperation(format!(
                "Unknown column: {column_name}"
            )));
        }

        let mut pk_cols: Vec<&ColumnMetadata> = table_columns
            .iter()
            .filter(|c| c.primary_key_position > 0)
            .collect();
        pk_cols.sort_by_key(|c| c.primary_key_position);
        if pk_cols.is_empty() {
            return Err(DbError::InvalidOperation(
                "Table has no primary key; cannot update row safely.".to_string(),
            ));
        }

        let qualified = quote_pg_qualified(table_name);
        let (where_sql, where_values) = build_pg_pk_where(locator, 2)?;
        let returning_cols: Vec<String> = table_columns.iter().map(column_select_expr).collect();

        let update_sql = format!(
            "UPDATE {qualified} SET {} = $1 WHERE {where_sql} RETURNING {}",
            quote_pg_ident(column_name),
            returning_cols.join(", ")
        );

        let mut bind_vals = Vec::with_capacity(1 + where_values.len());
        bind_vals.push(new_value.clone());
        bind_vals.extend(where_values);

        self.with_savepoint_or_tx("mind_cell_edit", |client| {
            let pg_params: Vec<PgBindParam<'_>> = bind_vals.iter().map(PgBindParam).collect();
            let param_refs: Vec<&(dyn ToSql + Sync)> =
                pg_params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();

            let returned = client
                .query(&update_sql, param_refs.as_slice())
                .map_err(|err| map_pg_error(&update_sql, err))?;

            if returned.len() != 1 {
                return Err(DbError::InvalidOperation(format!(
                    "Expected 1 updated row, found {}. Update aborted.",
                    returned.len()
                )));
            }

            let row_cells = row_to_cells(&returned[0])?;
            let new_pk_pairs = pk_cols
                .iter()
                .filter_map(|pk| {
                    table_columns
                        .iter()
                        .position(|c| c.name == pk.name)
                        .map(|idx| (pk.name.clone(), row_cells[idx].clone()))
                })
                .collect();

            Ok((row_cells, RowLocator::PrimaryKey(new_pk_pairs)))
        })
    }

    pub fn insert_table_row(
        &self,
        table_name: &str,
        values: &[(String, CellValue)],
    ) -> DbResult<()> {
        let (is_table, table_columns) = self.read_relation_info(table_name)?;
        if !is_table {
            return Err(DbError::InvalidOperation(
                "Views are read-only.".to_string(),
            ));
        }
        for (col_name, _) in values {
            if !table_columns.iter().any(|c| c.name == *col_name) {
                return Err(DbError::InvalidOperation(format!(
                    "Unknown column: {col_name}"
                )));
            }
        }

        let qualified = quote_pg_qualified(table_name);
        let mut client = self.client.lock().expect("postgres client lock");

        if values.is_empty() {
            let sql = format!("INSERT INTO {qualified} DEFAULT VALUES");
            client
                .execute(&sql, &[])
                .map_err(|err| map_pg_error(&sql, err))?;
            return Ok(());
        }

        let col_list: Vec<String> = values.iter().map(|(c, _)| quote_pg_ident(c)).collect();
        let placeholders: Vec<String> = (1..=values.len()).map(|i| format!("${i}")).collect();
        let sql = format!(
            "INSERT INTO {qualified} ({}) VALUES ({})",
            col_list.join(", "),
            placeholders.join(", ")
        );

        let pg_params: Vec<PgBindParam<'_>> = values.iter().map(|(_, v)| PgBindParam(v)).collect();
        let param_refs: Vec<&(dyn ToSql + Sync)> =
            pg_params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();
        client
            .execute(&sql, param_refs.as_slice())
            .map_err(|err| map_pg_error(&sql, err))?;
        Ok(())
    }

    pub fn delete_table_row(&self, table_name: &str, locator: &RowLocator) -> DbResult<()> {
        let (is_table, _) = self.read_relation_info(table_name)?;
        if !is_table {
            return Err(DbError::InvalidOperation(
                "Views are read-only.".to_string(),
            ));
        }

        let qualified = quote_pg_qualified(table_name);
        let (where_sql, where_values) = build_pg_pk_where(locator, 1)?;
        let delete_sql = format!("DELETE FROM {qualified} WHERE {where_sql}");

        self.with_savepoint_or_tx("mind_row_delete", |client| {
            let pg_params: Vec<PgBindParam<'_>> = where_values.iter().map(PgBindParam).collect();
            let param_refs: Vec<&(dyn ToSql + Sync)> =
                pg_params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();
            let affected = client
                .execute(&delete_sql, param_refs.as_slice())
                .map_err(|err| map_pg_error(&delete_sql, err))?;
            if affected != 1 {
                return Err(DbError::InvalidOperation(format!(
                    "Expected 1 deleted row, affected {affected}. Delete aborted."
                )));
            }
            Ok(())
        })
    }
}
