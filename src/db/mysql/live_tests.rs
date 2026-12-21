use crate::db::backend::{
    ConnectionConfig, CsvImportRequest, DatabaseBackend, InspectionReportKind, IntegrityCheckMode,
    MaintenanceOperation,
};
use crate::db::query::{CellValue, RowLocator, TableQuery};
use crate::db::registry::DriverRegistry;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use testcontainers_modules::mysql::Mysql;
use testcontainers_modules::testcontainers::runners::SyncRunner;
use testcontainers_modules::testcontainers::{Container, ImageExt};

static UNIQUE_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_test_suffix() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = UNIQUE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}_{}_{}", std::process::id(), ts, seq)
}

struct SqlCleanupGuard<'a> {
    backend: &'a dyn DatabaseBackend,
    stmts: Vec<String>,
}

impl Drop for SqlCleanupGuard<'_> {
    fn drop(&mut self) {
        for stmt in &self.stmts {
            let _ = self.backend.execute_with_params(stmt, &[]);
        }
    }
}

struct TempArtifactGuard(PathBuf);

impl Drop for TempArtifactGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

enum MySqlTestTarget {
    External(ConnectionConfig),
    Container {
        _container: Box<Container<Mysql>>,
        config: ConnectionConfig,
    },
}

impl MySqlTestTarget {
    fn config(&self) -> &ConnectionConfig {
        match self {
            Self::External(cfg) => cfg,
            Self::Container { config, .. } => config,
        }
    }
}

fn validate_external_mysql_database(db: &str, allow_external: bool) -> Result<(), String> {
    if !allow_external {
        return Err(
            "External MySQL testing requires explicit opt-in: set MIND_TEST_ALLOW_EXTERNAL_DB=1 alongside MIND_TEST_MYSQL_URL.".into(),
        );
    }
    let normalized = db.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || matches!(
            normalized.as_str(),
            "mysql" | "sys" | "information_schema" | "performance_schema" | "test"
        )
    {
        return Err(format!(
            "Refusing to run destructive live tests against system/default MySQL database '{db}'."
        ));
    }
    if !normalized.contains("test") && !normalized.contains("mind_it") {
        return Err(format!(
            "Refusing to run live tests against non-disposable MySQL database '{db}'. Database name must contain 'test' or 'mind_it'."
        ));
    }
    Ok(())
}

fn parse_mysql_url(raw: &str, allow_external: bool) -> Result<ConnectionConfig, String> {
    let stripped = raw
        .strip_prefix("mysql://")
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must start with mysql://".to_string())?;
    let (auth, rest) = stripped
        .split_once('@')
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must include credentials".to_string())?;
    let (user, password) = auth.split_once(':').unwrap_or((auth, ""));
    let (host_port, db_and_query) = rest
        .split_once('/')
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must specify a disposable database name".to_string())?;
    let (database, _query) = db_and_query.split_once('?').unwrap_or((db_and_query, ""));
    validate_external_mysql_database(database, allow_external)?;
    let (host, port) = host_port.split_once(':').unwrap_or((host_port, "3306"));

    let mut cfg = ConnectionConfig::new("mysql")
        .with_param("host", host)
        .with_param("port", port)
        .with_param("database", database)
        .with_param("user", user)
        .with_param("sslmode", "disable");
    if !password.is_empty() {
        cfg = cfg.with_param("password", password);
    }
    Ok(cfg)
}

fn start_mysql_test_target() -> Option<MySqlTestTarget> {
    if let Ok(raw) = std::env::var("MIND_TEST_MYSQL_URL") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let allow_external = std::env::var("MIND_TEST_ALLOW_EXTERNAL_DB")
                .ok()
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let cfg =
                parse_mysql_url(trimmed, allow_external).expect("invalid MIND_TEST_MYSQL_URL");
            return Some(MySqlTestTarget::External(cfg));
        }
    }

    let use_containers = std::env::var("MIND_TEST_CONTAINERS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !use_containers {
        return None;
    }

    let container = Mysql::default()
        .with_tag("8.1")
        .start()
        .expect("start MySQL 8.1 testcontainer (ensure Docker or Podman socket is running)");
    let host = container
        .get_host()
        .expect("get MySQL container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(3306)
        .expect("get MySQL container mapped port");

    let config = ConnectionConfig::new("mysql")
        .with_param("host", host)
        .with_param("port", port.to_string())
        .with_param("database", "test")
        .with_param("user", "root")
        .with_param("sslmode", "disable");

    Some(MySqlTestTarget::Container {
        _container: Box::new(container),
        config,
    })
}

#[test]
fn live_mysql_end_to_end_suite() {
    let Some(target) = start_mysql_test_target() else {
        return;
    };
    let cfg = target.config();

    let registry = DriverRegistry::with_builtin_drivers();

    // TLS validation: missing root CA under verify-full must fail before connecting.
    let bad_tls = cfg
        .clone()
        .with_param("sslmode", "verify-full")
        .with_param("sslrootcert", "/nonexistent/mind-ca.pem");
    assert!(registry.connect(&bad_tls).is_err());

    let backend = registry.connect(cfg).expect("connect live mysql");
    assert_eq!(backend.driver_id(), "mysql");

    let _cleanup_guard = SqlCleanupGuard {
        backend: backend.as_ref(),
        stmts: vec![
            "DROP VIEW IF EXISTS v_orders".into(),
            "DROP TRIGGER IF EXISTS trg_orders_ai".into(),
            "DROP PROCEDURE IF EXISTS sp_ping".into(),
            "DROP TABLE IF EXISTS orders".into(),
            "DROP TABLE IF EXISTS customers".into(),
            "DROP TABLE IF EXISTS csv_items".into(),
        ],
    };

    // Clean slate + schema objects (tables, FK, index, view, trigger, routine).
    for stmt in [
        "DROP VIEW IF EXISTS v_orders",
        "DROP TRIGGER IF EXISTS trg_orders_ai",
        "DROP PROCEDURE IF EXISTS sp_ping",
        "DROP TABLE IF EXISTS orders",
        "DROP TABLE IF EXISTS customers",
        "DROP TABLE IF EXISTS csv_items",
        "CREATE TABLE customers (id INT PRIMARY KEY, name VARCHAR(64) NOT NULL, created_on DATE)",
        "CREATE TABLE orders (id INT PRIMARY KEY, customer_id INT NOT NULL, total DOUBLE, INDEX idx_cust (customer_id), CONSTRAINT fk_cust FOREIGN KEY (customer_id) REFERENCES customers(id) ON UPDATE CASCADE ON DELETE CASCADE)",
        "CREATE VIEW v_orders AS SELECT id, customer_id, total FROM orders",
        "CREATE PROCEDURE sp_ping() SELECT 1",
    ] {
        backend.execute_with_params(stmt, &[]).expect(stmt);
    }

    // Transactions & rollback/commit.
    backend.begin_transaction().expect("begin tx");
    assert!(backend.in_transaction());
    backend
        .insert_table_row(
            "customers",
            &[
                ("id".into(), CellValue::Integer(1)),
                ("name".into(), CellValue::Text("Temp".into())),
            ],
        )
        .expect("insert in tx");
    backend.rollback_transaction().expect("rollback tx");
    assert!(!backend.in_transaction());

    backend
        .insert_table_row(
            "customers",
            &[
                ("id".into(), CellValue::Integer(1)),
                ("name".into(), CellValue::Text("Alice".into())),
                ("created_on".into(), CellValue::Text("2026-12-21".into())),
            ],
        )
        .expect("insert customer");
    backend
        .insert_table_row(
            "orders",
            &[
                ("id".into(), CellValue::Integer(10)),
                ("customer_id".into(), CellValue::Integer(1)),
                ("total".into(), CellValue::Float(42.5)),
            ],
        )
        .expect("insert order");

    // Temporal value formatting.
    let res = backend
        .execute_with_params(
            "SELECT created_on FROM customers WHERE id = ?",
            &[CellValue::Integer(1)],
        )
        .expect("select date");
    assert_eq!(res.rows[0][0], CellValue::Text("2026-12-21".into()));

    // Schema introspection.
    let snapshot = backend.load_schema_snapshot().expect("schema snapshot");
    assert!(snapshot.tables.iter().any(|t| t.name == "customers"));
    assert!(snapshot.tables.iter().any(|t| t.name == "orders"));
    let orders_tbl = snapshot.tables.iter().find(|t| t.name == "orders").unwrap();
    assert_eq!(orders_tbl.foreign_keys.len(), 1);
    assert_eq!(orders_tbl.foreign_keys[0].referenced_table, "customers");
    assert!(snapshot.objects.iter().any(|o| o.name == "v_orders"));
    assert!(snapshot.objects.iter().any(|o| o.name == "idx_cust"));
    assert!(snapshot.objects.iter().any(|o| o.name == "sp_ping"));

    // Table browse + inline edit (including PK edit).
    let page = backend
        .fetch_table_rows(&TableQuery {
            table_name: "customers".into(),
            limit: 50,
            offset: 0,
            sort_column: Some("id".into()),
            sort_direction: None,
            filter_where: None,
            search_text: Some("Alice".into()),
        })
        .expect("fetch table rows");
    assert!(page.editable);
    assert_eq!(page.total_rows, 1);
    let loc = page.row_locators[0].clone().expect("pk locator");

    let (updated_row, updated_loc) = backend
        .update_table_cell("customers", &loc, "name", &CellValue::Text("Alicia".into()))
        .expect("update non-pk cell");
    assert_eq!(updated_row.len(), 3);
    assert_eq!(updated_row[1], CellValue::Text("Alicia".into()));

    let (_, new_pk_loc) = backend
        .update_table_cell("customers", &updated_loc, "id", &CellValue::Integer(2))
        .expect("update pk cell");
    assert_eq!(
        new_pk_loc,
        RowLocator::PrimaryKey(vec![("id".into(), CellValue::Integer(2))])
    );
    backend
        .delete_table_row("customers", &new_pk_loc)
        .expect("delete customer");

    // EXPLAIN & validation with offset.
    let plan = backend
        .explain_query_plan_with_params(
            "SELECT * FROM customers WHERE id = ?",
            &[CellValue::Integer(1)],
        )
        .expect("explain");
    assert!(!plan.is_empty());

    let issues = backend.validate_statements(&[
        (0, "SELECT * FROM customers;".into()),
        (25, "SELECT * FORM customers;".into()),
    ]);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].statement_offset, 25);

    // CSV import.
    let csv = backend
        .import_csv(&CsvImportRequest {
            table_name: "csv_items".into(),
            create_table: true,
            columns: vec![
                ("id".into(), "INTEGER".into()),
                ("label".into(), "TEXT".into()),
            ],
            rows: vec![
                vec![CellValue::Integer(1), CellValue::Text("one".into())],
                vec![CellValue::Integer(2), CellValue::Text("two".into())],
            ],
        })
        .expect("csv import");
    assert_eq!(csv.rows_imported, 2);

    // Maintenance & CHECK TABLE.
    backend
        .run_maintenance(&MaintenanceOperation::Analyze {
            target: Some("csv_items".into()),
        })
        .expect("analyze table");
    let check = backend
        .run_integrity_check(IntegrityCheckMode::Quick)
        .expect("check table");
    assert!(check.ok, "unexpected integrity issues: {:?}", check.issues);

    // Admin stats & cancel token.
    let size = backend
        .inspect_stats(InspectionReportKind::DatabaseSize)
        .expect("db size");
    assert!(!size.result.rows.is_empty());
    let activity = backend
        .inspect_stats(InspectionReportKind::ActivityMonitor)
        .expect("activity monitor");
    assert!(!activity.result.rows.is_empty());
    backend.cancel_token().cancel();

    let _ = backend;
}

fn has_tool(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn live_mysql_backup_restore_suite() {
    let Some(target) = start_mysql_test_target() else {
        return;
    };
    let require_tools = std::env::var("MIND_TEST_REQUIRE_BACKUP_TOOLS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !has_tool("mysqldump") || !has_tool("mysql") {
        if require_tools {
            panic!("mysqldump and mysql are required when MIND_TEST_REQUIRE_BACKUP_TOOLS=1");
        }
        eprintln!("SKIPPED live_mysql_backup_restore_suite: mysqldump/mysql not in PATH");
        return;
    }

    let cfg = target.config();
    let registry = DriverRegistry::with_builtin_drivers();
    let mut backend = registry.connect(cfg).expect("connect live mysql");
    let tbl = format!("mind_it_bk_{}", unique_test_suffix());
    backend
        .execute_with_params(
            &format!("CREATE TABLE `{tbl}` (id INT PRIMARY KEY, label VARCHAR(64) NOT NULL)"),
            &[],
        )
        .expect("create backup test table");
    backend
        .execute_with_params(
            &format!("INSERT INTO `{tbl}` (id, label) VALUES (1, 'one'), (2, 'two')"),
            &[],
        )
        .expect("seed backup test table");

    let backup_path =
        std::env::temp_dir().join(format!("mind_mysql_live_{}.sql", unique_test_suffix()));
    let _backup_guard = TempArtifactGuard(backup_path.clone());
    let report = backend.backup_to(&backup_path).expect("mysqldump backup");
    assert!(report.bytes > 0);
    backend
        .execute_with_params(&format!("DROP TABLE `{tbl}`"), &[])
        .expect("drop before restore");
    let restore = backend.restore_from(&backup_path).expect("mysql restore");

    let schema = restore.schema.expect("schema snapshot after restore");
    assert!(
        schema.tables.iter().any(|t| t.name == tbl),
        "restored schema missing {tbl}"
    );
    let restored = backend
        .execute_with_params(&format!("SELECT id, label FROM `{tbl}` ORDER BY id"), &[])
        .expect("query restored rows");
    assert_eq!(restored.rows.len(), 2);
    assert_eq!(restored.rows[0][1].display_text(), "one");
    assert_eq!(restored.rows[1][1].display_text(), "two");

    let _ = backend.execute_with_params(&format!("DROP TABLE IF EXISTS `{tbl}`"), &[]);
}

#[cfg(test)]
mod unit_tests {
    use super::{parse_mysql_url, validate_external_mysql_database};

    #[test]
    fn rejects_dangerous_external_mysql_databases() {
        assert!(validate_external_mysql_database("mind_test_db", false).is_err());
        for bad in [
            "",
            "mysql",
            "sys",
            "information_schema",
            "performance_schema",
            "test",
            "production",
            "shop",
        ] {
            assert!(validate_external_mysql_database(bad, true).is_err());
        }
        assert!(validate_external_mysql_database("mind_test_db", true).is_ok());
        assert!(parse_mysql_url("mysql://root:pw@localhost:3306/mind_test_db", false).is_err());
        assert!(parse_mysql_url("mysql://root:pw@localhost:3306/mysql", true).is_err());
        assert!(parse_mysql_url("mysql://root:pw@localhost:3306/production", true).is_err());
        assert!(parse_mysql_url("mysql://root:pw@localhost:3306/mind_test_db", true).is_ok());
    }
}
