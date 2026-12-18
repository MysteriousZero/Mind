use crate::db::backend::{BackendCapabilities, CancelToken, ConnectionConfig, DatabaseBackend};
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::{ColumnMetadata, ForeignKeyMetadata};
use crate::db::query::{CellValue, QueryResult, RowLocator, TablePage, TableQuery};
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};
use mysql::prelude::Queryable;
use mysql::{Conn, OptsBuilder, Row, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct NoopCancel;
impl CancelToken for NoopCancel {
    fn cancel(&self) {}
}

pub struct MySqlBackend {
    conn: Mutex<Conn>,
    in_transaction: AtomicBool,
}

impl MySqlBackend {
    pub fn connect(config: &ConnectionConfig) -> DbResult<Box<dyn DatabaseBackend>> {
        let host = config
            .param("host")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("localhost");
        let port = config
            .param("port")
            .unwrap_or("3306")
            .parse::<u16>()
            .map_err(|_| {
                DbError::InvalidOperation(
                    "Invalid MySQL port; expected a number from 1 to 65535.".into(),
                )
            })?;
        let user = config
            .param("user")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                DbError::InvalidOperation("MySQL connection requires a user name.".into())
            })?;
        let database = config
            .param("database")
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let mut opts = OptsBuilder::new()
            .ip_or_hostname(Some(host))
            .tcp_port(port)
            .user(Some(user))
            .pass(config.param("password"))
            .db_name(database)
            .tcp_connect_timeout(Some(Duration::from_secs(10)))
            .read_timeout(Some(Duration::from_secs(60)))
            .write_timeout(Some(Duration::from_secs(60)));
        if let Some(ca) = config.param("sslrootcert").filter(|v| !v.trim().is_empty()) {
            opts = opts
                .ssl_opts(mysql::SslOpts::default().with_root_cert_path(Some(PathBuf::from(ca))));
        }
        let conn = Conn::new(opts)
            .map_err(|e| DbError::InvalidOperation(format!("MySQL connection failed: {e}")))?;
        Ok(Box::new(Self {
            conn: Mutex::new(conn),
            in_transaction: AtomicBool::new(false),
        }))
    }

    fn query(&self, sql: &str, params: &[CellValue]) -> DbResult<QueryResult> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let values: Vec<Value> = params.iter().map(to_mysql_value).collect();
        let (columns, affected, rows) = if params.is_empty() {
            let result = conn.query_iter(sql).map_err(|e| mysql_error(sql, e))?;
            let columns: Vec<String> = result
                .columns()
                .as_ref()
                .iter()
                .map(|c| c.name_str().into_owned())
                .collect();
            let affected = result.affected_rows() as usize;
            let rows = result
                .collect::<mysql::Result<Vec<_>>>()
                .map_err(|e| mysql_error(sql, e))?;
            (columns, affected, rows)
        } else {
            let result = conn
                .exec_iter(sql, values)
                .map_err(|e| mysql_error(sql, e))?;
            let columns: Vec<String> = result
                .columns()
                .as_ref()
                .iter()
                .map(|c| c.name_str().into_owned())
                .collect();
            let affected = result.affected_rows() as usize;
            let rows = result
                .collect::<mysql::Result<Vec<_>>>()
                .map_err(|e| mysql_error(sql, e))?;
            (columns, affected, rows)
        };
        let cells = rows.iter().map(row_to_cells).collect();
        update_tx_state(&self.in_transaction, sql);
        let affected_rows = if columns.is_empty() {
            Some(affected)
        } else {
            None
        };
        Ok(QueryResult {
            columns,
            rows: cells,
            affected_rows,
        })
    }

    fn load_columns(&self, table: &str) -> DbResult<Vec<ColumnMetadata>> {
        let (schema, name) = split_table_name(table);
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let rows: Vec<Row> = conn.exec(
            "SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, COLUMN_KEY, ORDINAL_POSITION FROM information_schema.columns WHERE table_schema = COALESCE(?, DATABASE()) AND table_name = ? ORDER BY ORDINAL_POSITION",
            (schema, name),
        ).map_err(|e| mysql_error("load table columns", e))?;
        Ok(rows
            .iter()
            .map(|r| ColumnMetadata {
                name: row_string(r, 0),
                data_type: row_string(r, 1),
                not_null: row_string(r, 2) == "NO",
                default_value: r.get::<Option<String>, _>(3).flatten(),
                primary_key_position: if row_string(r, 4) == "PRI" {
                    row_i32(r, 5)
                } else {
                    0
                },
            })
            .collect())
    }
}

impl DatabaseBackend for MySqlBackend {
    fn driver_id(&self) -> &'static str {
        "mysql"
    }
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            transactions: true,
            explain_plan: true,
            csv_import: true,
            ..Default::default()
        }
    }
    fn cancel_token(&self) -> Box<dyn CancelToken> {
        Box::new(NoopCancel)
    }
    fn execute_with_params(&self, sql: &str, params: &[CellValue]) -> DbResult<QueryResult> {
        self.query(sql, params)
    }

    fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot> {
        let mut conn = self.conn.lock().expect("mysql connection lock");
        let schemas: Vec<String> = conn.query("SELECT schema_name FROM information_schema.schemata WHERE schema_name NOT IN ('information_schema', 'mysql', 'performance_schema', 'sys') ORDER BY schema_name")
            .map_err(|e| mysql_error("load MySQL schemas", e))?;
        let objects: Vec<(String, String, String)> = conn.exec(
            "SELECT table_schema, table_name, table_type FROM information_schema.tables WHERE table_schema = COALESCE(?, DATABASE()) ORDER BY table_name",
            (schemas.first().cloned(),),
        ).map_err(|e| mysql_error("load MySQL tables", e))?;
        let mut snapshot = SchemaSnapshot {
            schemas: schemas.clone(),
            ..Default::default()
        };
        for (schema, name, kind) in objects {
            let qualified = if schema == schemas.first().cloned().unwrap_or_default() {
                name.clone()
            } else {
                format!("{schema}.{name}")
            };
            if kind == "VIEW" {
                snapshot.objects.push(SchemaObject {
                    name: qualified,
                    object_type: SchemaObjectType::View,
                    table_name: None,
                    detail: None,
                    sql: None,
                });
            } else {
                snapshot.objects.push(SchemaObject {
                    name: qualified.clone(),
                    object_type: SchemaObjectType::Table,
                    table_name: None,
                    detail: None,
                    sql: None,
                });
                snapshot.tables.push(TableSchema {
                    name: qualified,
                    columns: Vec::new(),
                    foreign_keys: Vec::new(),
                });
            }
        }
        let selected_schema = schemas.first().cloned().unwrap_or_default();
        for table in &mut snapshot.tables {
            let (schema, name) = if let Some((s, n)) = table.name.split_once('.') {
                (s.to_string(), n.to_string())
            } else {
                (selected_schema.clone(), table.name.clone())
            };
            let rows: Vec<Row> = conn.exec(
                "SELECT c.COLUMN_NAME, c.COLUMN_TYPE, c.IS_NULLABLE, c.COLUMN_DEFAULT, c.COLUMN_KEY, c.ORDINAL_POSITION FROM information_schema.columns c WHERE c.table_schema = ? AND c.table_name = ? ORDER BY c.ORDINAL_POSITION",
                (&schema, &name),
            ).map_err(|e| mysql_error("load MySQL columns", e))?;
            table.columns = rows
                .iter()
                .map(|r| ColumnMetadata {
                    name: row_string(r, 0),
                    data_type: row_string(r, 1),
                    not_null: row_string(r, 2) == "NO",
                    default_value: r.get::<Option<String>, _>(3).flatten(),
                    primary_key_position: if row_string(r, 4) == "PRI" {
                        row_i32(r, 5)
                    } else {
                        0
                    },
                })
                .collect();
            let fk_rows: Vec<Row> = conn.exec("SELECT CONSTRAINT_NAME, COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME, UPDATE_RULE, DELETE_RULE FROM information_schema.key_column_usage k JOIN information_schema.referential_constraints r USING (CONSTRAINT_SCHEMA, CONSTRAINT_NAME, TABLE_NAME) WHERE k.TABLE_SCHEMA = ? AND k.TABLE_NAME = ? AND k.REFERENCED_TABLE_NAME IS NOT NULL ORDER BY k.CONSTRAINT_NAME, k.ORDINAL_POSITION", (&schema,&name)).map_err(|e| mysql_error("load MySQL foreign keys",e))?;
            table.foreign_keys = fk_rows
                .iter()
                .enumerate()
                .map(|(i, r)| ForeignKeyMetadata {
                    id: i as i32,
                    sequence: 1,
                    referenced_table: row_string(r, 2),
                    from_column: row_string(r, 1),
                    to_column: r.get::<Option<String>, _>(3).flatten(),
                    on_update: row_string(r, 4),
                    on_delete: row_string(r, 5),
                })
                .collect();
        }
        Ok(snapshot)
    }

    fn fetch_table_rows(&self, query: &TableQuery) -> DbResult<TablePage> {
        let columns = self.load_columns(&query.table_name)?;
        let table = quote_mysql_qualified(&query.table_name);
        let mut where_parts = Vec::new();
        let mut params = Vec::new();
        if let Some(search) = query
            .search_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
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
        let count = self.query(&format!("SELECT COUNT(*) FROM {table}{where_sql}"), &params)?;
        let total_rows = count
            .rows
            .first()
            .and_then(|r| r.first())
            .map(|v| v.display_text().parse().unwrap_or(0))
            .unwrap_or(0);
        let sort = query
            .sort_column
            .as_deref()
            .filter(|s| columns.iter().any(|c| c.name == *s))
            .map(|s| {
                format!(
                    " ORDER BY {} {}",
                    quote_mysql_ident(s),
                    if query.sort_direction == Some(crate::db::query::SortDirection::Desc) {
                        "DESC"
                    } else {
                        "ASC"
                    }
                )
            })
            .unwrap_or_default();
        let sql = format!(
            "SELECT * FROM {table}{where_sql}{sort} LIMIT {} OFFSET {}",
            query.limit, query.offset
        );
        let result = self.query(&sql, &params)?;
        let mut pk: Vec<ColumnMetadata> = columns
            .iter()
            .filter(|c| c.primary_key_position > 0)
            .cloned()
            .collect();
        pk.sort_by_key(|c| c.primary_key_position);
        let editable = !pk.is_empty();
        let locators = if pk.is_empty() {
            vec![None; result.rows.len()]
        } else {
            result
                .rows
                .iter()
                .map(|row| {
                    Some(RowLocator::PrimaryKey(
                        pk.iter()
                            .filter_map(|c| {
                                result
                                    .columns
                                    .iter()
                                    .position(|name| name == &c.name)
                                    .map(|i| (c.name.clone(), row[i].clone()))
                            })
                            .collect(),
                    ))
                })
                .collect()
        };
        Ok(TablePage {
            result,
            total_rows,
            editable,
            columns,
            row_locators: locators,
            read_only_reason: if editable {
                None
            } else {
                Some("Table has no primary key; read-only in MySQL.".into())
            },
        })
    }

    fn explain_query_plan_with_params(
        &self,
        sql: &str,
        params: &[CellValue],
    ) -> DbResult<Vec<crate::db::query::ExplainPlanRow>> {
        let result = self.query(&format!("EXPLAIN {sql}"), params)?;
        Ok(result
            .rows
            .into_iter()
            .enumerate()
            .map(|(i, row)| crate::db::query::ExplainPlanRow {
                id: i as i64,
                parent: 0,
                detail: row
                    .into_iter()
                    .map(|c| c.display_text())
                    .collect::<Vec<_>>()
                    .join(" | "),
            })
            .collect())
    }

    fn in_transaction(&self) -> bool {
        self.in_transaction.load(Ordering::SeqCst)
    }
    fn begin_transaction(&self) -> DbResult<()> {
        self.query("START TRANSACTION", &[])?;
        self.in_transaction.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn commit_transaction(&self) -> DbResult<()> {
        self.query("COMMIT", &[])?;
        self.in_transaction.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn rollback_transaction(&self) -> DbResult<()> {
        self.query("ROLLBACK", &[])?;
        self.in_transaction.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn update_table_cell(
        &self,
        table_name: &str,
        locator: &RowLocator,
        column_name: &str,
        new_value: &CellValue,
    ) -> DbResult<(Vec<CellValue>, RowLocator)> {
        let RowLocator::PrimaryKey(pairs) = locator else {
            return Err(DbError::InvalidOperation(
                "MySQL row updates require a primary key.".into(),
            ));
        };
        let where_sql = pairs
            .iter()
            .map(|(n, v)| {
                if matches!(v, CellValue::Null) {
                    format!("{} IS NULL", quote_mysql_ident(n))
                } else {
                    format!("{} = ?", quote_mysql_ident(n))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut values = vec![new_value.clone()];
        values.extend(
            pairs
                .iter()
                .filter(|(_, v)| !matches!(v, CellValue::Null))
                .map(|(_, v)| v.clone()),
        );
        let sql = format!(
            "UPDATE {} SET {} = ? WHERE {where_sql}",
            quote_mysql_qualified(table_name),
            quote_mysql_ident(column_name)
        );
        self.query(&sql, &values)?;
        let page = self.fetch_table_rows(&TableQuery {
            table_name: table_name.into(),
            limit: 1,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })?;
        let _ = page;
        Ok((Vec::new(), locator.clone()))
    }
    fn insert_table_row(&self, table_name: &str, values: &[(String, CellValue)]) -> DbResult<()> {
        if values.is_empty() {
            self.query(
                &format!(
                    "INSERT INTO {} () VALUES ()",
                    quote_mysql_qualified(table_name)
                ),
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
        self.query(
            &format!(
                "INSERT INTO {} ({cols}) VALUES ({marks})",
                quote_mysql_qualified(table_name)
            ),
            &values.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>(),
        )?;
        Ok(())
    }
    fn delete_table_row(&self, table_name: &str, locator: &RowLocator) -> DbResult<()> {
        let RowLocator::PrimaryKey(pairs) = locator else {
            return Err(DbError::InvalidOperation(
                "MySQL row deletions require a primary key.".into(),
            ));
        };
        let where_sql = pairs
            .iter()
            .map(|(n, v)| {
                if matches!(v, CellValue::Null) {
                    format!("{} IS NULL", quote_mysql_ident(n))
                } else {
                    format!("{} = ?", quote_mysql_ident(n))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let vals = pairs
            .iter()
            .filter(|(_, v)| !matches!(v, CellValue::Null))
            .map(|(_, v)| v.clone())
            .collect::<Vec<_>>();
        self.query(
            &format!(
                "DELETE FROM {} WHERE {where_sql}",
                quote_mysql_qualified(table_name)
            ),
            &vals,
        )?;
        Ok(())
    }
}

fn mysql_error(_sql: &str, err: mysql::Error) -> DbError {
    DbError::SqlInput {
        message: err.to_string(),
        offset: None,
    }
}
fn to_mysql_value(v: &CellValue) -> Value {
    match v {
        CellValue::Null => Value::NULL,
        CellValue::Integer(n) => Value::Int(*n),
        CellValue::Float(n) => Value::Double(*n),
        CellValue::Text(s) => Value::Bytes(s.as_bytes().to_vec()),
        CellValue::Bytes(b) => Value::Bytes(b.clone()),
    }
}
fn from_mysql_value(v: &Value) -> CellValue {
    match v {
        Value::NULL => CellValue::Null,
        Value::Int(n) => CellValue::Integer(*n),
        Value::UInt(n) => i64::try_from(*n)
            .map(CellValue::Integer)
            .unwrap_or_else(|_| CellValue::Text(n.to_string())),
        Value::Float(n) => CellValue::Float(*n as f64),
        Value::Double(n) => CellValue::Float(*n),
        Value::Bytes(b) => match String::from_utf8(b.clone()) {
            Ok(s) => CellValue::Text(s),
            Err(_) => CellValue::Bytes(b.clone()),
        },
        Value::Date(..) | Value::Time(..) => CellValue::Text(format!("{v:?}")),
    }
}
fn row_to_cells(row: &Row) -> Vec<CellValue> {
    (0..row.len())
        .map(|i| {
            row.as_ref(i)
                .map(from_mysql_value)
                .unwrap_or(CellValue::Null)
        })
        .collect()
}
fn row_string(row: &Row, index: usize) -> String {
    row.get::<Option<String>, _>(index)
        .flatten()
        .unwrap_or_default()
}
fn row_i32(row: &Row, index: usize) -> i32 {
    row.get::<Option<i32>, _>(index).flatten().unwrap_or(0)
}
fn split_table_name(name: &str) -> (Option<&str>, &str) {
    name.split_once('.')
        .map(|(s, n)| (Some(s), n))
        .unwrap_or((None, name))
}
fn quote_mysql_ident(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}
fn quote_mysql_qualified(name: &str) -> String {
    name.split('.')
        .map(quote_mysql_ident)
        .collect::<Vec<_>>()
        .join(".")
}
fn update_tx_state(flag: &AtomicBool, sql: &str) {
    let first = sql
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(';')
        .to_ascii_uppercase();
    if first == "BEGIN" || first == "START" {
        flag.store(true, Ordering::SeqCst)
    } else if first == "COMMIT" || first == "ROLLBACK" {
        flag.store(false, Ordering::SeqCst)
    }
}
