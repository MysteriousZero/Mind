#[path = "live_tests_backup.rs"]
mod backup;
#[path = "live_tests_helpers.rs"]
mod helpers;
#[path = "live_tests_unit.rs"]
mod unit_tests;

use crate::common::test_helpers::{SqlCleanupGuard, unique_test_suffix};
use helpers::start_postgres_test_target;
use mind::db::backend::{CsvImportRequest, InspectionReportKind, MaintenanceOperation};
use mind::db::query::{CellValue, RowLocator, SortDirection, TableQuery};
use mind::db::registry::DriverRegistry;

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
