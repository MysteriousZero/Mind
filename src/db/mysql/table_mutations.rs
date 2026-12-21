use super::connection::{
    MySqlDatabase, map_mysql_error, query_with_conn, row_to_cells, to_mysql_value,
};
use super::schema_reader::{quote_mysql_ident, quote_mysql_qualified};
use super::table_ops::{build_mysql_pk_where, read_relation_info};
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator};
use mysql::Value;
use mysql::prelude::Queryable;

impl MySqlDatabase {
    pub fn update_table_cell(
        &self,
        table_name: &str,
        locator: &RowLocator,
        column_name: &str,
        new_value: &CellValue,
    ) -> DbResult<(Vec<CellValue>, RowLocator)> {
        let (is_table, table_columns) = {
            let mut conn = self.conn.lock().expect("mysql connection lock");
            read_relation_info(&mut conn, table_name)?
        };
        if !is_table {
            return Err(DbError::InvalidOperation("Views are read-only.".into()));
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
                "Table has no primary key; cannot update row safely.".into(),
            ));
        }

        let qualified = quote_mysql_qualified(table_name);
        let (where_sql, where_values) = build_mysql_pk_where(locator)?;
        let update_sql = format!(
            "UPDATE {qualified} SET {} = ? WHERE {where_sql}",
            quote_mysql_ident(column_name)
        );

        let mut update_params = Vec::with_capacity(1 + where_values.len());
        update_params.push(new_value.clone());
        update_params.extend(where_values);

        // Compute the locator that should match the row after UPDATE (handles PK edits).
        let RowLocator::PrimaryKey(old_pairs) = locator else {
            return Err(DbError::InvalidOperation(
                "MySQL row updates require primary-key identification.".into(),
            ));
        };
        let post_update_pairs: Vec<(String, CellValue)> = old_pairs
            .iter()
            .map(|(k, v)| {
                if k == column_name {
                    (k.clone(), new_value.clone())
                } else {
                    (k.clone(), v.clone())
                }
            })
            .collect();
        let (select_where, select_values) =
            build_mysql_pk_where(&RowLocator::PrimaryKey(post_update_pairs))?;

        let select_cols = table_columns
            .iter()
            .map(|c| quote_mysql_ident(&c.name))
            .collect::<Vec<_>>()
            .join(", ");
        let select_sql = format!("SELECT {select_cols} FROM {qualified} WHERE {select_where}");

        self.with_savepoint_or_tx("mind_cell_edit", |conn| {
            let affected = query_with_conn(conn, &update_sql, &update_params)?
                .affected_rows
                .unwrap_or(0);
            if affected > 1 {
                return Err(DbError::InvalidOperation(format!(
                    "Expected at most 1 updated row, found {affected}. Update aborted."
                )));
            }

            let mysql_params: Vec<Value> = select_values.iter().map(to_mysql_value).collect();
            let rows = conn
                .exec_iter(&select_sql, mysql_params)
                .map_err(|e| map_mysql_error(&select_sql, e))?
                .collect::<mysql::Result<Vec<_>>>()
                .map_err(|e| map_mysql_error(&select_sql, e))?;

            if rows.len() != 1 {
                return Err(DbError::InvalidOperation(format!(
                    "Expected 1 updated row, found {}. Update aborted.",
                    rows.len()
                )));
            }

            let row_cells = row_to_cells(&rows[0]);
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
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let (is_table, table_columns) = read_relation_info(&mut conn, table_name)?;
        if !is_table {
            return Err(DbError::InvalidOperation("Views are read-only.".into()));
        }
        for (col_name, _) in values {
            if !table_columns.iter().any(|c| c.name == *col_name) {
                return Err(DbError::InvalidOperation(format!(
                    "Unknown column: {col_name}"
                )));
            }
        }

        let qualified = quote_mysql_qualified(table_name);
        if values.is_empty() {
            query_with_conn(
                &mut conn,
                &format!("INSERT INTO {qualified} () VALUES ()"),
                &[],
            )?;
            return Ok(());
        }
        let cols = values
            .iter()
            .map(|(n, _)| quote_mysql_ident(n))
            .collect::<Vec<_>>()
            .join(", ");
        let marks = vec!["?"; values.len()].join(", ");
        let params: Vec<CellValue> = values.iter().map(|(_, v)| v.clone()).collect();
        query_with_conn(
            &mut conn,
            &format!("INSERT INTO {qualified} ({cols}) VALUES ({marks})"),
            &params,
        )?;
        Ok(())
    }

    pub fn delete_table_row(&self, table_name: &str, locator: &RowLocator) -> DbResult<()> {
        let (is_table, _) = {
            let mut conn = self.conn.lock().expect("mysql connection lock");
            read_relation_info(&mut conn, table_name)?
        };
        if !is_table {
            return Err(DbError::InvalidOperation("Views are read-only.".into()));
        }
        let (where_sql, values) = build_mysql_pk_where(locator)?;
        let delete_sql = format!(
            "DELETE FROM {} WHERE {where_sql}",
            quote_mysql_qualified(table_name)
        );
        self.with_savepoint_or_tx("mind_row_delete", |conn| {
            let affected = query_with_conn(conn, &delete_sql, &values)?
                .affected_rows
                .unwrap_or(0);
            if affected != 1 {
                return Err(DbError::InvalidOperation(format!(
                    "Expected 1 deleted row, found {affected}. Delete aborted."
                )));
            }
            Ok(())
        })
    }
}
