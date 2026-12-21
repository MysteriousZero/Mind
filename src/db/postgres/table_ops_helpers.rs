use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::postgres::connection::{PostgresDatabase, map_pg_error};
use crate::db::postgres::schema_reader::quote_pg_ident;
use crate::db::query::{CellValue, RowLocator};
use postgres::Client;

pub(in crate::db::postgres) fn column_select_expr(col: &ColumnMetadata) -> String {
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

pub(in crate::db::postgres) fn build_pg_pk_where(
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
    pub(in crate::db::postgres) fn with_savepoint_or_tx<T>(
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
}
