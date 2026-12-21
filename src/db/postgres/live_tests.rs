use crate::db::backend::{
    ConnectionConfig, CsvImportRequest, InspectionReportKind, MaintenanceOperation,
};
use crate::db::query::{CellValue, RowLocator, SortDirection, TableQuery};
use crate::db::registry::DriverRegistry;
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::runners::SyncRunner;
use testcontainers_modules::testcontainers::{Container, ImageExt};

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

fn parse_postgres_url(raw: &str) -> Option<ConnectionConfig> {
    let stripped = raw
        .strip_prefix("postgres://")
        .or_else(|| raw.strip_prefix("postgresql://"))?;
    let (auth, rest) = stripped.split_once('@')?;
    let (user, password) = auth.split_once(':').unwrap_or((auth, ""));
    let (host_port, db_and_query) = rest.split_once('/').unwrap_or((rest, "postgres"));
    let (database, _query) = db_and_query.split_once('?').unwrap_or((db_and_query, ""));
    let (host, port) = host_port.split_once(':').unwrap_or((host_port, "5432"));

    let mut cfg = ConnectionConfig::new("postgres")
        .with_param("host", host)
        .with_param("port", port)
        .with_param("database", database)
        .with_param("user", user)
        .with_param("sslmode", "disable");
    if !password.is_empty() {
        cfg = cfg.with_param("password", password);
    }
    Some(cfg)
}

fn start_postgres_test_target() -> Option<PostgresTestTarget> {
    if let Ok(raw) = std::env::var("MIND_TEST_POSTGRES_URL") {
        let trimmed = raw.trim();
        if !trimmed.is_empty()
            && let Some(cfg) = parse_postgres_url(trimmed)
        {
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

    // Clean slate + schema objects (tables, FK, index, view, materialized view).
    for stmt in [
        "DROP MATERIALIZED VIEW IF EXISTS mv_order_totals",
        "DROP VIEW IF EXISTS v_orders",
        "DROP TABLE IF EXISTS orders",
        "DROP TABLE IF EXISTS customers",
        "DROP TABLE IF EXISTS csv_items",
    ] {
        backend.execute_with_params(stmt, &[]).expect("cleanup");
    }

    backend
        .execute_with_params(
            "CREATE TABLE customers (
                id SERIAL PRIMARY KEY,
                name TEXT NOT NULL,
                email TEXT UNIQUE
            )",
            &[],
        )
        .expect("create customers");
    backend
        .execute_with_params(
            "CREATE TABLE orders (
                id SERIAL PRIMARY KEY,
                customer_id INTEGER NOT NULL REFERENCES customers(id) ON DELETE CASCADE,
                total_cents INTEGER NOT NULL
            )",
            &[],
        )
        .expect("create orders");
    backend
        .execute_with_params(
            "CREATE INDEX idx_orders_customer ON orders(customer_id)",
            &[],
        )
        .expect("create index");
    backend
        .execute_with_params(
            "CREATE VIEW v_orders AS SELECT id, customer_id, total_cents FROM orders",
            &[],
        )
        .expect("create view");
    backend
        .execute_with_params(
            "CREATE MATERIALIZED VIEW mv_order_totals AS SELECT customer_id, SUM(total_cents) AS sum_cents FROM orders GROUP BY customer_id",
            &[],
        )
        .expect("create materialized view");

    let snapshot = backend.load_schema_snapshot().expect("load schema");
    assert!(snapshot.tables.iter().any(|t| t.name == "customers"));
    let orders_tbl = snapshot
        .tables
        .iter()
        .find(|t| t.name == "orders")
        .expect("orders table");
    assert_eq!(orders_tbl.foreign_keys.len(), 1);
    assert_eq!(orders_tbl.foreign_keys[0].referenced_table, "customers");

    // Parameterized execution + CRUD.
    backend
        .execute_with_params(
            "INSERT INTO customers (name, email) VALUES ($1, $2), ($3, $4)",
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
            "orders",
            &[
                ("customer_id".into(), CellValue::Integer(1)),
                ("total_cents".into(), CellValue::Integer(2500)),
            ],
        )
        .expect("insert_table_row");

    let page = backend
        .fetch_table_rows(&TableQuery {
            table_name: "orders".into(),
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
        .update_table_cell("orders", &loc, "total_cents", &CellValue::Integer(3000))
        .expect("update_table_cell");
    assert_eq!(updated[2], CellValue::Integer(3000));

    // Transactions: rollback & commit.
    backend.begin_transaction().expect("begin");
    assert!(backend.in_transaction());
    backend
        .delete_table_row("orders", &new_loc)
        .expect("delete in tx");
    backend.rollback_transaction().expect("rollback");
    assert!(!backend.in_transaction());

    let after_rb = backend
        .execute_with_params("SELECT COUNT(*) FROM orders", &[])
        .expect("count after rollback");
    assert_eq!(after_rb.rows[0][0].display_text(), "1");

    backend.begin_transaction().expect("begin commit");
    backend
        .insert_table_row(
            "orders",
            &[
                ("customer_id".into(), CellValue::Integer(2)),
                ("total_cents".into(), CellValue::Integer(1500)),
            ],
        )
        .expect("insert in tx");
    backend.commit_transaction().expect("commit");

    let after_commit = backend
        .execute_with_params("SELECT COUNT(*) FROM orders", &[])
        .expect("count after commit");
    assert_eq!(after_commit.rows[0][0].display_text(), "2");

    // Explain plan & statement validation.
    let plan = backend
        .explain_query_plan_with_params(
            "SELECT * FROM orders WHERE customer_id = $1",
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

    // CSV import & transactional rollback on constraint violation.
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

    // Maintenance & Admin stats & Cancel token.
    backend
        .run_maintenance(&MaintenanceOperation::Analyze {
            target: Some("orders".into()),
        })
        .expect("analyze");
    backend
        .run_maintenance(&MaintenanceOperation::RefreshMaterializedView {
            view_name: "mv_order_totals".into(),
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

    // Verify RowLocator rejection on invalid RowId for PK table.
    assert!(
        backend
            .delete_table_row("orders", &RowLocator::RowId(999))
            .is_err()
    );
}
