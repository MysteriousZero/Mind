use crate::db::backend::{
    ConnectionConfig, CsvImportRequest, InspectionReportKind, IntegrityCheckMode,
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
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = UNIQUE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{:x}_{:x}_{:x}", std::process::id(), ts & 0xffff_ffff, seq)
}

struct SqlCleanupGuard {
    config: ConnectionConfig,
    stmts: Vec<String>,
}

impl Drop for SqlCleanupGuard {
    fn drop(&mut self) {
        if let Ok(backend) = DriverRegistry::with_builtin_drivers().connect(&self.config) {
            for stmt in &self.stmts {
                let _ = backend.execute_with_params(stmt, &[]);
            }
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

fn pct_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("incomplete percent-encoding in URL".into());
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_| "invalid percent-encoding in URL".to_string())?;
            let val = u8::from_str_radix(hex, 16)
                .map_err(|_| format!("invalid percent-encoding '%{hex}' in URL"))?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "URL component is not valid UTF-8".into())
}

fn parse_mysql_url(raw: &str, allow_external: bool) -> Result<ConnectionConfig, String> {
    let stripped = raw
        .strip_prefix("mysql://")
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must start with mysql://".to_string())?;
    let (auth, rest) = stripped
        .split_once('@')
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must include credentials".to_string())?;
    let (raw_user, raw_password) = auth.split_once(':').unwrap_or((auth, ""));
    let user = pct_decode(raw_user)?;
    let password = pct_decode(raw_password)?;
    let (host_port, db_and_query) = rest
        .split_once('/')
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must specify a disposable database name".to_string())?;
    let (raw_database, query) = db_and_query.split_once('?').unwrap_or((db_and_query, ""));
    let database = pct_decode(raw_database)?;
    validate_external_mysql_database(&database, allow_external)?;
    let (host, port) = host_port.split_once(':').unwrap_or((host_port, "3306"));
    if host.trim().is_empty() {
        return Err("MIND_TEST_MYSQL_URL must include a host".to_string());
    }
    if port.parse::<u16>().is_err() {
        return Err(format!("MIND_TEST_MYSQL_URL has invalid port '{port}'"));
    }

    let mut sslmode = "disable".to_string();
    let mut sslrootcert: Option<String> = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(raw_k)?;
        let val = pct_decode(raw_v)?;
        match key.as_str() {
            "sslmode" | "ssl-mode" if !val.is_empty() => sslmode = val,
            "sslrootcert" | "sslca" if !val.is_empty() => sslrootcert = Some(val),
            _ => {}
        }
    }

    let mut cfg = ConnectionConfig::new("mysql")
        .with_param("host", host)
        .with_param("port", port)
        .with_param("database", &database)
        .with_param("user", &user)
        .with_param("sslmode", &sslmode);
    if let Some(ca) = sslrootcert {
        cfg = cfg.with_param("sslrootcert", &ca);
    }
    if !password.is_empty() {
        cfg = cfg.with_param("password", &password);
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

    let sfx = unique_test_suffix();
    let customers = format!("mind_it_{sfx}_cust");
    let orders = format!("mind_it_{sfx}_ord");
    let v_orders = format!("mind_it_{sfx}_v_ord");
    let sp_ping = format!("mind_it_{sfx}_sp");
    let csv_items = format!("mind_it_{sfx}_csv");
    let idx_cust = format!("idx_mind_it_{sfx}_cust");
    let fk_cust = format!("fk_mind_it_{sfx}_cust");

    let _cleanup_guard = SqlCleanupGuard {
        config: cfg.clone(),
        stmts: vec![
            format!("DROP VIEW IF EXISTS {v_orders}"),
            format!("DROP PROCEDURE IF EXISTS {sp_ping}"),
            format!("DROP TABLE IF EXISTS {orders}"),
            format!("DROP TABLE IF EXISTS {customers}"),
            format!("DROP TABLE IF EXISTS {csv_items}"),
        ],
    };

    // Schema objects (tables, FK, index, view, routine).
    for stmt in [
        format!(
            "CREATE TABLE {customers} (id INT PRIMARY KEY, name VARCHAR(64) NOT NULL, created_on DATE)"
        ),
        format!(
            "CREATE TABLE {orders} (id INT PRIMARY KEY, customer_id INT NOT NULL, total DOUBLE, INDEX {idx_cust} (customer_id), CONSTRAINT {fk_cust} FOREIGN KEY (customer_id) REFERENCES {customers}(id) ON UPDATE CASCADE ON DELETE CASCADE)"
        ),
        format!("CREATE VIEW {v_orders} AS SELECT id, customer_id, total FROM {orders}"),
        format!("CREATE PROCEDURE {sp_ping}() SELECT 1"),
    ] {
        backend.execute_with_params(&stmt, &[]).expect(&stmt);
    }

    // Transactions & rollback/commit.
    backend.begin_transaction().expect("begin tx");
    assert!(backend.in_transaction());
    backend
        .insert_table_row(
            &customers,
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
            &customers,
            &[
                ("id".into(), CellValue::Integer(1)),
                ("name".into(), CellValue::Text("Alice".into())),
                ("created_on".into(), CellValue::Text("2026-12-21".into())),
            ],
        )
        .expect("insert customer");
    backend
        .insert_table_row(
            &orders,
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
            &format!("SELECT created_on FROM {customers} WHERE id = ?"),
            &[CellValue::Integer(1)],
        )
        .expect("select date");
    assert_eq!(res.rows[0][0], CellValue::Text("2026-12-21".into()));

    // Schema introspection.
    let snapshot = backend.load_schema_snapshot().expect("schema snapshot");
    assert!(snapshot.tables.iter().any(|t| t.name == customers));
    assert!(snapshot.tables.iter().any(|t| t.name == orders));
    let orders_tbl = snapshot.tables.iter().find(|t| t.name == orders).unwrap();
    assert_eq!(orders_tbl.foreign_keys.len(), 1);
    assert_eq!(orders_tbl.foreign_keys[0].referenced_table, customers);
    assert!(snapshot.objects.iter().any(|o| o.name == v_orders));
    assert!(snapshot.objects.iter().any(|o| o.name == idx_cust));
    assert!(snapshot.objects.iter().any(|o| o.name == sp_ping));

    // Table browse + inline edit (including PK edit).
    let page = backend
        .fetch_table_rows(&TableQuery {
            table_name: customers.clone(),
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
        .update_table_cell(&customers, &loc, "name", &CellValue::Text("Alicia".into()))
        .expect("update non-pk cell");
    assert_eq!(updated_row.len(), 3);
    assert_eq!(updated_row[1], CellValue::Text("Alicia".into()));

    let (_, new_pk_loc) = backend
        .update_table_cell(&customers, &updated_loc, "id", &CellValue::Integer(2))
        .expect("update pk cell");
    assert_eq!(
        new_pk_loc,
        RowLocator::PrimaryKey(vec![("id".into(), CellValue::Integer(2))])
    );
    backend
        .delete_table_row(&customers, &new_pk_loc)
        .expect("delete customer");

    // EXPLAIN & validation with offset.
    let plan = backend
        .explain_query_plan_with_params(
            &format!("SELECT * FROM {customers} WHERE id = ?"),
            &[CellValue::Integer(1)],
        )
        .expect("explain");
    assert!(!plan.is_empty());

    let issues = backend.validate_statements(&[
        (0, format!("SELECT * FROM {customers};")),
        (30, format!("SELECT * FORM {customers};")),
    ]);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].statement_offset, 30);

    // CSV import.
    let csv = backend
        .import_csv(&CsvImportRequest {
            table_name: csv_items.clone(),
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
            target: Some(csv_items),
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
    let _table_guard = SqlCleanupGuard {
        config: cfg.clone(),
        stmts: vec![format!("DROP TABLE IF EXISTS `{tbl}`")],
    };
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
}

#[cfg(test)]
mod unit_tests {
    use super::{
        TempArtifactGuard, parse_mysql_url, unique_test_suffix, validate_external_mysql_database,
    };
    use std::collections::HashSet;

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

    #[test]
    fn parses_percent_encoded_credentials_and_query_params() {
        let cfg = parse_mysql_url(
            "mysql://user%40org:p%40ss%3A1%2F2@db.example.com:3307/mind_test_db?sslmode=verify-ca&sslrootcert=%2Ftmp%2Fca.pem",
            true,
        )
        .expect("valid mysql url");
        assert_eq!(cfg.params.get("user").map(String::as_str), Some("user@org"));
        assert_eq!(
            cfg.params.get("password").map(String::as_str),
            Some("p@ss:1/2")
        );
        assert_eq!(
            cfg.params.get("host").map(String::as_str),
            Some("db.example.com")
        );
        assert_eq!(cfg.params.get("port").map(String::as_str), Some("3307"));
        assert_eq!(
            cfg.params.get("database").map(String::as_str),
            Some("mind_test_db")
        );
        assert_eq!(
            cfg.params.get("sslmode").map(String::as_str),
            Some("verify-ca")
        );
        assert_eq!(
            cfg.params.get("sslrootcert").map(String::as_str),
            Some("/tmp/ca.pem")
        );

        assert!(parse_mysql_url("mysql://u:p%ZZ@localhost:3306/mind_test_db", true).is_err());
    }

    #[test]
    fn unique_suffixes_are_distinct_and_within_identifier_limits() {
        let mut seen = HashSet::new();
        for _ in 0..16 {
            let sfx = unique_test_suffix();
            assert!(seen.insert(sfx.clone()), "duplicate suffix {sfx}");
            assert!(format!("idx_mind_it_{sfx}_cust").len() <= 64);
        }
    }

    #[test]
    fn temp_artifact_guard_cleans_up_on_panic() {
        let path =
            std::env::temp_dir().join(format!("mind_mysql_guard_{}.tmp", unique_test_suffix()));
        std::fs::write(&path, b"temp").expect("write temp file");
        let res = std::panic::catch_unwind(|| {
            let _guard = TempArtifactGuard(path.clone());
            panic!("simulated test failure");
        });
        assert!(res.is_err());
        assert!(
            !path.exists(),
            "TempArtifactGuard must remove file on panic"
        );
    }
}
