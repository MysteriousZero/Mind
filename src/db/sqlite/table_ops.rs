use super::connection::{Database, collect_statement_result, to_sqlite_value};
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, QueryResult, RowLocator, SortDirection, TablePage, TableQuery};
use rusqlite::OptionalExtension;
use rusqlite::types::{ToSql, Value};

impl Database {
    pub fn fetch_table_rows(&self, query: &TableQuery) -> DbResult<TablePage> {
        let escaped_name = query.table_name.replace('"', "\"\"");
        let object_type: Option<String> = self
            .connection
            .query_row(
                "SELECT type FROM sqlite_schema WHERE name = ?1",
                [&query.table_name],
                |row| row.get(0),
            )
            .optional()?;

        let is_table = object_type.as_deref() == Some("table");
        let table_columns = self.get_table_columns(&query.table_name)?;

        let mut pk_columns: Vec<&ColumnMetadata> = table_columns
            .iter()
            .filter(|col| col.primary_key_position > 0)
            .collect();
        pk_columns.sort_by_key(|col| col.primary_key_position);

        let has_rowid = if is_table {
            self.connection
                .prepare(&format!("SELECT _rowid_ FROM \"{escaped_name}\" LIMIT 0"))
                .is_ok()
        } else {
            false
        };

        let (editable, read_only_reason) = if !is_table {
            (false, Some("Views are read-only".to_string()))
        } else if pk_columns.is_empty() && !has_rowid {
            (
                false,
                Some("Table has no primary key or rowid".to_string()),
            )
        } else {
            (true, None)
        };

        let mut where_clauses = Vec::new();
        let mut search_pattern: Option<String> = None;

        if let Some(search) = query
            .search_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !table_columns.is_empty()
        {
            let escaped_like = search
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            search_pattern = Some(format!("%{escaped_like}%"));

            let search_preds = table_columns
                .iter()
                .map(|col| {
                    let col_name = col.name.replace('"', "\"\"");
                    format!("CAST(\"{col_name}\" AS TEXT) LIKE ?1 ESCAPE '\\'")
                })
                .collect::<Vec<_>>()
                .join(" OR ");
            where_clauses.push(format!("({search_preds})"));
        }

        if let Some(filter) = query
            .filter_where
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let body = strip_leading_where(filter);
            if !body.is_empty() {
                where_clauses.push(format!("({body})"));
            }
        }

        let where_sql = if where_clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_clauses.join(" AND "))
        };

        let order_sql = match (&query.sort_column, query.sort_direction) {
            (Some(col_name), Some(dir))
                if table_columns.iter().any(|col| &col.name == col_name) =>
            {
                let escaped_col = col_name.replace('"', "\"\"");
                let dir_str = match dir {
                    SortDirection::Asc => "ASC",
                    SortDirection::Desc => "DESC",
                };
                format!(" ORDER BY \"{escaped_col}\" {dir_str}")
            }
            _ => String::new(),
        };

        let count_sql = format!("SELECT COUNT(*) FROM \"{escaped_name}\"{where_sql}");
        let total_rows: i64 = if let Some(pattern) = &search_pattern {
            self.connection
                .query_row(&count_sql, [pattern], |row| row.get(0))?
        } else {
            self.connection.query_row(&count_sql, [], |row| row.get(0))?
        };

        let select_cols = if has_rowid {
            "_rowid_ AS _mind_rowid, *"
        } else {
            "*"
        };

        let limit_val = query.limit as i64;
        let offset_val = query.offset as i64;
        let raw_result = if let Some(pattern) = &search_pattern {
            let data_sql = format!(
                "SELECT {select_cols} FROM \"{escaped_name}\"{where_sql}{order_sql} LIMIT ?2 OFFSET ?3"
            );
            let mut statement = self.connection.prepare(&data_sql)?;
            let params: [&dyn ToSql; 3] = [pattern, &limit_val, &offset_val];
            collect_statement_result(&mut statement, &params[..])?
        } else {
            let data_sql = format!(
                "SELECT {select_cols} FROM \"{escaped_name}\"{where_sql}{order_sql} LIMIT ?1 OFFSET ?2"
            );
            let mut statement = self.connection.prepare(&data_sql)?;
            collect_statement_result(&mut statement, [limit_val, offset_val])?
        };

        let (result, row_locators) = if has_rowid {
            let columns = raw_result.columns.into_iter().skip(1).collect::<Vec<_>>();
            let mut rows = Vec::with_capacity(raw_result.rows.len());
            let mut locators = Vec::with_capacity(raw_result.rows.len());

            for raw_row in raw_result.rows {
                let mut iter = raw_row.into_iter();
                let rowid = match iter.next() {
                    Some(CellValue::Integer(id)) => Some(id),
                    _ => None,
                };
                let row_values: Vec<CellValue> = iter.collect();
                let locator = if editable {
                    build_row_locator(&pk_columns, &columns, &row_values, rowid)
                } else {
                    None
                };
                rows.push(row_values);
                locators.push(locator);
            }

            (
                QueryResult {
                    columns,
                    rows,
                    affected_rows: None,
                },
                locators,
            )
        } else {
            let locators = raw_result
                .rows
                .iter()
                .map(|row_values| {
                    if editable {
                        build_row_locator(&pk_columns, &raw_result.columns, row_values, None)
                    } else {
                        None
                    }
                })
                .collect();
            (raw_result, locators)
        };

        Ok(TablePage {
            result,
            total_rows: total_rows.max(0) as usize,
            editable,
            columns: table_columns,
            row_locators,
            read_only_reason,
        })
    }

    pub(super) fn ensure_editable_table(&self, table_name: &str) -> DbResult<Vec<ColumnMetadata>> {
        let object_type: Option<String> = self
            .connection
            .query_row(
                "SELECT type FROM sqlite_schema WHERE name = ?1",
                [table_name],
                |row| row.get(0),
            )
            .optional()?;
        if object_type.as_deref() != Some("table") {
            return Err(DbError::InvalidOperation(
                "Only tables can be edited".to_string(),
            ));
        }

        self.get_table_columns(table_name)
    }

    pub fn update_table_cell(
        &self,
        table_name: &str,
        locator: &RowLocator,
        column_name: &str,
        new_value: &CellValue,
    ) -> DbResult<(Vec<CellValue>, RowLocator)> {
        let table_columns = self.ensure_editable_table(table_name)?;
        if !table_columns.iter().any(|col| col.name == column_name) {
            return Err(DbError::InvalidOperation(format!(
                "Unknown column: {column_name}"
            )));
        }

        let escaped_table = table_name.replace('"', "\"\"");
        let escaped_col = column_name.replace('"', "\"\"");

        if let RowLocator::PrimaryKey(pairs) = locator
            && new_value == &CellValue::Null
            && pairs.iter().any(|(col, _)| col == column_name)
        {
            return Err(DbError::InvalidOperation(
                "Primary key column cannot be set to NULL".to_string(),
            ));
        }

        let (where_sql, where_values) = build_locator_where(locator, 2)?;
        let update_sql = format!(
            "UPDATE \"{escaped_table}\" SET \"{escaped_col}\" = ?1 WHERE {where_sql}"
        );

        let new_sql_value = to_sqlite_value(new_value);
        let mut param_values: Vec<Value> = Vec::with_capacity(1 + where_values.len());
        param_values.push(new_sql_value);
        param_values.extend(where_values);
        let param_refs: Vec<&dyn ToSql> = param_values.iter().map(|v| v as &dyn ToSql).collect();

        self.connection.execute_batch("SAVEPOINT mind_cell_edit;")?;
        let update_res = self.connection.execute(&update_sql, param_refs.as_slice());
        let affected = match update_res {
            Ok(count) => count,
            Err(error) => {
                let _ = self
                    .connection
                    .execute_batch("ROLLBACK TO mind_cell_edit; RELEASE mind_cell_edit;");
                return Err(error.into());
            }
        };

        if affected != 1 {
            let _ = self
                .connection
                .execute_batch("ROLLBACK TO mind_cell_edit; RELEASE mind_cell_edit;");
            return Err(DbError::InvalidOperation(format!(
                "Update matched {affected} row(s); rolled back for safety"
            )));
        }

        self.connection.execute_batch("RELEASE mind_cell_edit;")?;

        let new_locator = match locator {
            RowLocator::PrimaryKey(pairs) => {
                let updated_pairs = pairs
                    .iter()
                    .map(|(col, val)| {
                        if col == column_name {
                            (col.clone(), new_value.clone())
                        } else {
                            (col.clone(), val.clone())
                        }
                    })
                    .collect();
                RowLocator::PrimaryKey(updated_pairs)
            }
            RowLocator::RowId(id) => RowLocator::RowId(*id),
        };

        let (reselect_where, reselect_values) = build_locator_where(&new_locator, 1)?;
        let reselect_refs: Vec<&dyn ToSql> =
            reselect_values.iter().map(|v| v as &dyn ToSql).collect();
        let reselect_sql = format!("SELECT * FROM \"{escaped_table}\" WHERE {reselect_where}");

        let mut stmt = self.connection.prepare(&reselect_sql)?;
        let refreshed = collect_statement_result(&mut stmt, reselect_refs.as_slice())?;
        let row_values = refreshed.rows.into_iter().next().ok_or_else(|| {
            DbError::InvalidOperation("Updated row could not be reloaded".to_string())
        })?;

        Ok((row_values, new_locator))
    }
}

fn strip_leading_where(input: &str) -> &str {
    let trimmed = input.trim();
    if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("WHERE") {
        let rest = &trimmed[5..];
        if rest.is_empty() || rest.starts_with(char::is_whitespace) {
            return rest.trim_start();
        }
    }
    trimmed
}

fn build_row_locator(
    pk_columns: &[&ColumnMetadata],
    columns: &[String],
    row_values: &[CellValue],
    rowid: Option<i64>,
) -> Option<RowLocator> {
    if !pk_columns.is_empty() {
        let mut pairs = Vec::with_capacity(pk_columns.len());
        let mut all_present = true;
        for pk in pk_columns {
            if let Some(idx) = columns.iter().position(|c| c == &pk.name)
                && let Some(val) = row_values.get(idx)
                && *val != CellValue::Null
            {
                pairs.push((pk.name.clone(), val.clone()));
            } else {
                all_present = false;
                break;
            }
        }
        if all_present {
            return Some(RowLocator::PrimaryKey(pairs));
        }
    }

    rowid.map(RowLocator::RowId)
}

pub(super) fn build_locator_where(
    locator: &RowLocator,
    start_param: usize,
) -> DbResult<(String, Vec<Value>)> {
    match locator {
        RowLocator::PrimaryKey(pairs) => {
            if pairs.is_empty() {
                return Err(DbError::InvalidOperation(
                    "Empty primary key locator".to_string(),
                ));
            }
            let mut clauses = Vec::with_capacity(pairs.len());
            let mut values = Vec::with_capacity(pairs.len());
            for (idx, (col, val)) in pairs.iter().enumerate() {
                if *val == CellValue::Null {
                    return Err(DbError::InvalidOperation(
                        "Cannot locate row with NULL primary key value".to_string(),
                    ));
                }
                let escaped_col = col.replace('"', "\"\"");
                clauses.push(format!("\"{escaped_col}\" = ?{}", start_param + idx));
                values.push(to_sqlite_value(val));
            }
            Ok((clauses.join(" AND "), values))
        }
        RowLocator::RowId(id) => Ok((format!("_rowid_ = ?{start_param}"), vec![Value::Integer(*id)])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetches_paginated_table_rows() {
        let db = Database::open(":memory:").expect("open in-memory db");
        db.execute("CREATE TABLE \"my \"\"items\"\"\" (id INTEGER PRIMARY KEY, label TEXT);")
            .expect("create table");
        for i in 1..=5 {
            db.execute(&format!(
                "INSERT INTO \"my \"\"items\"\"\" (id, label) VALUES ({i}, 'item-{i}');"
            ))
            .expect("insert row");
        }

        let page1 = db
            .fetch_table_rows(&TableQuery {
                table_name: "my \"items\"".to_string(),
                limit: 2,
                offset: 0,
                sort_column: None,
                sort_direction: None,
                filter_where: None,
                search_text: None,
            })
            .expect("fetch page 1");
        assert_eq!(page1.total_rows, 5);
        assert!(page1.editable);
        assert_eq!(page1.result.columns, vec!["id", "label"]);
        assert_eq!(page1.result.rows.len(), 2);
        assert_eq!(page1.result.rows[0][0], CellValue::Integer(1));

        let page3 = db
            .fetch_table_rows(&TableQuery {
                table_name: "my \"items\"".to_string(),
                limit: 2,
                offset: 4,
                sort_column: None,
                sort_direction: None,
                filter_where: None,
                search_text: None,
            })
            .expect("fetch page 3");
        assert_eq!(page3.total_rows, 5);
        assert_eq!(page3.result.rows.len(), 1);
        assert_eq!(page3.result.rows[0][0], CellValue::Integer(5));
    }

    #[test]
    fn sorts_filters_and_searches_table_rows() {
        let db = Database::open(":memory:").expect("open in-memory db");
        db.execute("CREATE TABLE products (id INTEGER PRIMARY KEY, name TEXT, price INTEGER);")
            .expect("create products");
        db.execute(
            "INSERT INTO products (id, name, price) VALUES
             (1, 'Alpha 100%', 30),
             (2, 'Beta', 10),
             (3, 'Gamma 100%', 20);",
        )
        .expect("insert products");

        let searched = db
            .fetch_table_rows(&TableQuery {
                table_name: "products".to_string(),
                limit: 50,
                offset: 0,
                sort_column: Some("price".to_string()),
                sort_direction: Some(SortDirection::Desc),
                filter_where: None,
                search_text: Some("100%".to_string()),
            })
            .expect("search and sort");
        assert_eq!(searched.total_rows, 2);
        assert_eq!(searched.result.rows[0][0], CellValue::Integer(1));
        assert_eq!(searched.result.rows[1][0], CellValue::Integer(3));

        let filtered = db
            .fetch_table_rows(&TableQuery {
                table_name: "products".to_string(),
                limit: 50,
                offset: 0,
                sort_column: Some("price".to_string()),
                sort_direction: Some(SortDirection::Asc),
                filter_where: Some("WHERE price >= 20".to_string()),
                search_text: None,
            })
            .expect("filter and sort");
        assert_eq!(filtered.total_rows, 2);
        assert_eq!(filtered.result.rows[0][0], CellValue::Integer(3));
        assert_eq!(filtered.result.rows[1][0], CellValue::Integer(1));
    }

    #[test]
    fn updates_cells_safely_by_primary_key_and_rowid() {
        let db = Database::open(":memory:").expect("open in-memory db");
        db.execute("CREATE TABLE pk_tbl (a INTEGER, b TEXT, val TEXT, PRIMARY KEY (a, b));")
            .expect("create composite pk table");
        db.execute("INSERT INTO pk_tbl VALUES (1, 'x', 'old'), (1, 'y', 'keep');")
            .expect("insert pk rows");

        let page = db
            .fetch_table_rows(&TableQuery {
                table_name: "pk_tbl".to_string(),
                limit: 50,
                offset: 0,
                sort_column: None,
                sort_direction: None,
                filter_where: None,
                search_text: None,
            })
            .expect("fetch pk table");
        assert!(page.editable);
        let loc = page.row_locators[0].as_ref().expect("pk locator");
        assert!(matches!(loc, RowLocator::PrimaryKey(_)));

        let (updated, _) = db
            .update_table_cell("pk_tbl", loc, "val", &CellValue::Text("new".to_string()))
            .expect("update composite pk row");
        assert_eq!(updated[2], CellValue::Text("new".to_string()));

        db.execute("CREATE TABLE no_pk (name TEXT, qty INTEGER);")
            .expect("create no_pk");
        db.execute("INSERT INTO no_pk VALUES ('dup', 1), ('dup', 2);")
            .expect("insert duplicate values");

        let no_pk_page = db
            .fetch_table_rows(&TableQuery {
                table_name: "no_pk".to_string(),
                limit: 50,
                offset: 0,
                sort_column: None,
                sort_direction: None,
                filter_where: None,
                search_text: None,
            })
            .expect("fetch no_pk");
        assert!(no_pk_page.editable);
        let row2_loc = no_pk_page.row_locators[1].as_ref().expect("rowid locator");
        assert!(matches!(row2_loc, RowLocator::RowId(_)));

        let (updated_row2, _) = db
            .update_table_cell("no_pk", row2_loc, "qty", &CellValue::Integer(99))
            .expect("update second dup row via rowid");
        assert_eq!(updated_row2[1], CellValue::Integer(99));

        let check = db
            .execute("SELECT qty FROM no_pk ORDER BY _rowid_;")
            .expect("verify rows");
        assert_eq!(check.rows[0][0], CellValue::Integer(1));
        assert_eq!(check.rows[1][0], CellValue::Integer(99));

        db.execute("CREATE VIEW v_no_pk AS SELECT name, qty FROM no_pk;")
            .expect("create view");
        let view_page = db
            .fetch_table_rows(&TableQuery {
                table_name: "v_no_pk".to_string(),
                limit: 50,
                offset: 0,
                sort_column: None,
                sort_direction: None,
                filter_where: None,
                search_text: None,
            })
            .expect("fetch view");
        assert!(!view_page.editable);
        assert!(
            db.update_table_cell(
                "v_no_pk",
                &RowLocator::RowId(1),
                "qty",
                &CellValue::Integer(5)
            )
            .is_err()
        );
    }
}
