use crate::db::backend::{
    ConnectionConfig, CsvImportRequest, InspectionReportKind, MaintenanceOperation,
};
use crate::db::query::{CellValue, RowLocator, SortDirection, TableQuery};
use crate::db::registry::DriverRegistry;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use testcontainers_modules::postgres::Postgres;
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

enum PostgresTestTarget {
    External(ConnectionConfig),
    Container {
        _container: Box<Container<Postgres>>,
        config: ConnectionConfig,
    },
}

impl PostgresTestTarget {
    fn config(&self) -> &ConnectionConfig {
        match self {
            Self::External(cfg) => cfg,
            Self::Container { config, .. } => config,
        }
    }
}

fn validate_external_pg_database(db: &str, allow_external: bool) -> Result<(), String> {
    if !allow_external {
        return Err(
            "External PostgreSQL testing requires explicit opt-in: set MIND_TEST_ALLOW_EXTERNAL_DB=1 alongside MIND_TEST_POSTGRES_URL.".into(),
        );
    }
    let normalized = db.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || matches!(
            normalized.as_str(),
            "postgres" | "template0" | "template1" | "rdsadmin"
        )
    {
        return Err(format!(
            "Refusing to run destructive live tests against system/default PostgreSQL database '{db}'."
        ));
    }
    if !normalized.contains("test") && !normalized.contains("mind_it") {
        return Err(format!(
            "Refusing to run live tests against non-disposable PostgreSQL database '{db}'. Database name must contain 'test' or 'mind_it'."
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

fn parse_postgres_url(raw: &str, allow_external: bool) -> Result<ConnectionConfig, String> {
    let stripped = raw
        .strip_prefix("postgres://")
        .or_else(|| raw.strip_prefix("postgresql://"))
        .ok_or_else(|| {
            "MIND_TEST_POSTGRES_URL must start with postgres:// or postgresql://".to_string()
        })?;
    let (auth, rest) = stripped
        .split_once('@')
        .ok_or_else(|| "MIND_TEST_POSTGRES_URL must include credentials".to_string())?;
    let (raw_user, raw_password) = auth.split_once(':').unwrap_or((auth, ""));
    let user = pct_decode(raw_user)?;
    let password = pct_decode(raw_password)?;
    let (host_port, db_and_query) = rest.split_once('/').ok_or_else(|| {
        "MIND_TEST_POSTGRES_URL must specify a disposable database name".to_string()
    })?;
    let (raw_database, query) = db_and_query.split_once('?').unwrap_or((db_and_query, ""));
    let database = pct_decode(raw_database)?;
    validate_external_pg_database(&database, allow_external)?;
    let (host, port) = host_port.split_once(':').unwrap_or((host_port, "5432"));
    if host.trim().is_empty() {
        return Err("MIND_TEST_POSTGRES_URL must include a host".to_string());
    }
    if port.parse::<u16>().is_err() {
        return Err(format!("MIND_TEST_POSTGRES_URL has invalid port '{port}'"));
    }

    let mut sslmode = "disable".to_string();
    let mut sslrootcert: Option<String> = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(raw_k)?;
        let val = pct_decode(raw_v)?;
        match key.as_str() {
            "sslmode" if !val.is_empty() => sslmode = val,
            "sslrootcert" if !val.is_empty() => sslrootcert = Some(val),
            _ => {}
        }
    }

    let mut cfg = ConnectionConfig::new("postgres")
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

fn start_postgres_test_target() -> Option<PostgresTestTarget> {
    if let Ok(raw) = std::env::var("MIND_TEST_POSTGRES_URL") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let allow_external = std::env::var("MIND_TEST_ALLOW_EXTERNAL_DB")
                .ok()
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let cfg = parse_postgres_url(trimmed, allow_external)
                .expect("invalid MIND_TEST_POSTGRES_URL");
            return Some(PostgresTestTarget::External(cfg));
        }
    }

    let use_containers = std::env::var("MIND_TEST_CONTAINERS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !use_containers {
        return None;
    }

    let container = Postgres::default()
        .with_tag("16-alpine")
        .start()
        .expect("start PostgreSQL 16 testcontainer (ensure Docker or Podman socket is running)");
    let host = container
        .get_host()
        .expect("get PostgreSQL container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(5432)
        .expect("get PostgreSQL container mapped port");

    let config = ConnectionConfig::new("postgres")
        .with_param("host", host)
        .with_param("port", port.to_string())
        .with_param("database", "postgres")
        .with_param("user", "postgres")
        .with_param("password", "postgres")
        .with_param("sslmode", "disable");

    Some(PostgresTestTarget::Container {
        _container: Box::new(container),
        config,
    })
}

fn has_tool(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn live_postgres_end_to_end_suite() {
    let Some(target) = start_postgres_test_target() else {
        return;
    };
    let cfg = target.config();
    let registry = DriverRegistry::with_builtin_drivers();

    // TLS validation: missing root CA must fail before connecting.
    let bad_tls = cfg
        .clone()
        .with_param("sslmode", "verify-full")
        .with_param("sslrootcert", "/nonexistent/mind-ca.pem");
    assert!(registry.connect(&bad_tls).is_err());

    let backend = registry.connect(cfg).expect("connect live postgres");
    assert_eq!(backend.driver_id(), "postgres");

    let suffix = unique_test_suffix();
    let customers = format!("mind_it_{suffix}_customers");
    let orders = format!("mind_it_{suffix}_orders");
    let idx_orders = format!("idx_mind_it_{suffix}_orders_cust");
    let v_orders = format!("mind_it_{suffix}_v_orders");
    let mv_orders = format!("mind_it_{suffix}_mv_orders");
    let csv_tbl = format!("mind_it_{suffix}_csv");

    let _cleanup_guard = SqlCleanupGuard {
        config: cfg.clone(),
        stmts: vec![
            format!("DROP MATERIALIZED VIEW IF EXISTS {mv_orders}"),
            format!("DROP VIEW IF EXISTS {v_orders}"),
            format!("DROP TABLE IF EXISTS {orders}"),
            format!("DROP TABLE IF EXISTS {customers}"),
            format!("DROP TABLE IF EXISTS {csv_tbl}"),
        ],
    };

    backend
        .execute_with_params(
            &format!(
                "CREATE TABLE {customers} (
                    id SERIAL PRIMARY KEY,
                    name TEXT NOT NULL,
                    email TEXT UNIQUE
                )"
            ),
            &[],
        )
        .expect("create customers");
    backend
        .execute_with_params(
            &format!(
                "CREATE TABLE {orders} (
                    id SERIAL PRIMARY KEY,
                    customer_id INTEGER NOT NULL REFERENCES {customers}(id) ON DELETE CASCADE,
                    total_cents INTEGER NOT NULL
                )"
            ),
            &[],
        )
        .expect("create orders");
    backend
        .execute_with_params(
            &format!("CREATE INDEX {idx_orders} ON {orders}(customer_id)"),
            &[],
        )
        .expect("create index");
    backend
        .execute_with_params(
            &format!("CREATE VIEW {v_orders} AS SELECT id, customer_id, total_cents FROM {orders}"),
            &[],
        )
        .expect("create view");
    backend
        .execute_with_params(
            &format!(
                "CREATE MATERIALIZED VIEW {mv_orders} AS SELECT customer_id, SUM(total_cents) AS sum_cents FROM {orders} GROUP BY customer_id"
            ),
            &[],
        )
        .expect("create materialized view");

    let snapshot = backend.load_schema_snapshot().expect("load schema");
    assert!(snapshot.tables.iter().any(|t| t.name == customers));
    let orders_tbl = snapshot
        .tables
        .iter()
        .find(|t| t.name == orders)
        .expect("orders table");
    assert_eq!(orders_tbl.foreign_keys.len(), 1);
    assert_eq!(orders_tbl.foreign_keys[0].referenced_table, customers);

    // Parameterized execution + CRUD.
    backend
        .execute_with_params(
            &format!("INSERT INTO {customers} (name, email) VALUES ($1, $2), ($3, $4)"),
            &[
                CellValue::Text("Alice".into()),
                CellValue::Text("alice@example.com".into()),
                CellValue::Text("Bob".into()),
                CellValue::Text("bob@example.com".into()),
            ],
        )
        .expect("insert customers");

    backend
        .insert_table_row(
            &orders,
            &[
                ("customer_id".into(), CellValue::Integer(1)),
                ("total_cents".into(), CellValue::Integer(2500)),
            ],
        )
        .expect("insert_table_row");

    let page = backend
        .fetch_table_rows(&TableQuery {
            table_name: orders.clone(),
            limit: 10,
            offset: 0,
            sort_column: Some("id".into()),
            sort_direction: Some(SortDirection::Asc),
            filter_where: None,
            search_text: None,
        })
        .expect("fetch orders");
    assert_eq!(page.total_rows, 1);
    assert_eq!(page.row_locators.len(), 1);
    let loc = page.row_locators[0].clone().expect("pk locator");
    let (updated, new_loc) = backend
        .update_table_cell(&orders, &loc, "total_cents", &CellValue::Integer(3000))
        .expect("update_table_cell");
    assert_eq!(updated[2], CellValue::Integer(3000));

    // Transactions: rollback & commit.
    backend.begin_transaction().expect("begin");
    assert!(backend.in_transaction());
    backend
        .delete_table_row(&orders, &new_loc)
        .expect("delete in tx");
    backend.rollback_transaction().expect("rollback");
    assert!(!backend.in_transaction());

    let after_rb = backend
        .execute_with_params(&format!("SELECT COUNT(*) FROM {orders}"), &[])
        .expect("count after rollback");
    assert_eq!(after_rb.rows[0][0].display_text(), "1");

    backend.begin_transaction().expect("begin commit");
    backend
        .insert_table_row(
            &orders,
            &[
                ("customer_id".into(), CellValue::Integer(2)),
                ("total_cents".into(), CellValue::Integer(1500)),
            ],
        )
        .expect("insert in tx");
    backend.commit_transaction().expect("commit");

    let after_commit = backend
        .execute_with_params(&format!("SELECT COUNT(*) FROM {orders}"), &[])
        .expect("count after commit");
    assert_eq!(after_commit.rows[0][0].display_text(), "2");

    // Explain plan & statement validation.
    let plan = backend
        .explain_query_plan_with_params(
            &format!("SELECT * FROM {orders} WHERE customer_id = $1"),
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
            table_name: csv_tbl.clone(),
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

    // Maintenance & Admin stats & Cancel token.
    backend
        .run_maintenance(&MaintenanceOperation::Analyze {
            target: Some(orders.clone()),
        })
        .expect("analyze");
    backend
        .run_maintenance(&MaintenanceOperation::RefreshMaterializedView {
            view_name: mv_orders.clone(),
            concurrently: false,
        })
        .expect("refresh mv");

    let size = backend
        .inspect_stats(InspectionReportKind::DatabaseSize)
        .expect("db size");
    assert!(!size.result.rows.is_empty());
    let activity = backend
        .inspect_stats(InspectionReportKind::ActivityMonitor)
        .expect("activity monitor");
    assert!(!activity.result.rows.is_empty());
    backend.cancel_token().cancel();

    assert!(
        backend
            .delete_table_row(&orders, &RowLocator::RowId(999))
            .is_err()
    );
}

#[test]
fn live_postgres_backup_restore_suite() {
    let Some(target) = start_postgres_test_target() else {
        return;
    };
    let require_tools = std::env::var("MIND_TEST_REQUIRE_BACKUP_TOOLS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !has_tool("pg_dump") || !has_tool("pg_restore") {
        if require_tools {
            panic!("pg_dump and pg_restore are required when MIND_TEST_REQUIRE_BACKUP_TOOLS=1");
        }
        eprintln!("SKIPPED live_postgres_backup_restore_suite: pg_dump/pg_restore not in PATH");
        return;
    }

    let cfg = target.config();
    let registry = DriverRegistry::with_builtin_drivers();
    let mut backend = registry.connect(cfg).expect("connect live postgres");
    let tbl = format!("mind_it_bk_{}", unique_test_suffix());
    let _table_guard = SqlCleanupGuard {
        config: cfg.clone(),
        stmts: vec![format!("DROP TABLE IF EXISTS {tbl}")],
    };
    backend
        .execute_with_params(
            &format!("CREATE TABLE {tbl} (id INTEGER PRIMARY KEY, note TEXT NOT NULL)"),
            &[],
        )
        .expect("create backup test table");
    backend
        .execute_with_params(
            &format!("INSERT INTO {tbl} (id, note) VALUES (1, 'alpha'), (2, 'beta')"),
            &[],
        )
        .expect("seed backup test table");

    let dump_path =
        std::env::temp_dir().join(format!("mind_pg_live_{}.dump", unique_test_suffix()));
    let _dump_guard = TempArtifactGuard(dump_path.clone());
    let backup = backend.backup_to(&dump_path).expect("pg_dump backup");
    assert!(backup.bytes > 0);

    backend
        .execute_with_params(&format!("DROP TABLE {tbl}"), &[])
        .expect("drop before restore");
    let restore = backend.restore_from(&dump_path).expect("pg_restore");

    let schema = restore.schema.expect("schema snapshot after restore");
    assert!(
        schema.tables.iter().any(|t| t.name == tbl),
        "restored schema missing {tbl}"
    );
    let rows = backend
        .execute_with_params(&format!("SELECT id, note FROM {tbl} ORDER BY id"), &[])
        .expect("query restored rows");
    assert_eq!(rows.rows.len(), 2);
    assert_eq!(rows.rows[0][1].display_text(), "alpha");
    assert_eq!(rows.rows[1][1].display_text(), "beta");
}

#[cfg(test)]
mod unit_tests {
    use super::{
        TempArtifactGuard, parse_postgres_url, unique_test_suffix, validate_external_pg_database,
    };
    use std::collections::HashSet;

    #[test]
    fn rejects_dangerous_external_postgres_databases() {
        assert!(validate_external_pg_database("mind_test_db", false).is_err());
        for bad in [
            "",
            "postgres",
            "template0",
            "template1",
            "rdsadmin",
            "production",
            "shop",
        ] {
            assert!(validate_external_pg_database(bad, true).is_err());
        }
        assert!(validate_external_pg_database("mind_test_db", true).is_ok());
        assert!(parse_postgres_url("postgres://u:p@localhost:5432/mind_test_db", false).is_err());
        assert!(parse_postgres_url("postgres://u:p@localhost:5432/postgres", true).is_err());
        assert!(parse_postgres_url("postgres://u:p@localhost:5432/production", true).is_err());
        assert!(parse_postgres_url("postgres://u:p@localhost:5432/mind_test_db", true).is_ok());
    }

    #[test]
    fn parses_percent_encoded_credentials_and_query_params() {
        let cfg = parse_postgres_url(
            "postgresql://user%40org:p%40ss%3A1%2F2@db.example.com:5433/mind_test_db?sslmode=require&sslrootcert=%2Ftmp%2Fca.pem",
            true,
        )
        .expect("valid postgres url");
        assert_eq!(cfg.params.get("user").map(String::as_str), Some("user@org"));
        assert_eq!(
            cfg.params.get("password").map(String::as_str),
            Some("p@ss:1/2")
        );
        assert_eq!(
            cfg.params.get("host").map(String::as_str),
            Some("db.example.com")
        );
        assert_eq!(cfg.params.get("port").map(String::as_str), Some("5433"));
        assert_eq!(
            cfg.params.get("database").map(String::as_str),
            Some("mind_test_db")
        );
        assert_eq!(
            cfg.params.get("sslmode").map(String::as_str),
            Some("require")
        );
        assert_eq!(
            cfg.params.get("sslrootcert").map(String::as_str),
            Some("/tmp/ca.pem")
        );

        assert!(parse_postgres_url("postgres://u:p%ZZ@localhost:5432/mind_test_db", true).is_err());
    }

    #[test]
    fn unique_suffixes_are_distinct_and_within_identifier_limits() {
        let mut seen = HashSet::new();
        for _ in 0..16 {
            let sfx = unique_test_suffix();
            assert!(seen.insert(sfx.clone()), "duplicate suffix {sfx}");
            assert!(format!("idx_mind_it_{sfx}_orders_cust").len() <= 63);
        }
    }

    #[test]
    fn temp_artifact_guard_cleans_up_on_panic() {
        let path = std::env::temp_dir().join(format!("mind_pg_guard_{}.tmp", unique_test_suffix()));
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
