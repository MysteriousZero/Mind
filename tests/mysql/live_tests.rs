#[path = "live_tests_backup.rs"]
mod backup;
#[path = "live_tests_helpers.rs"]
mod helpers;
#[path = "live_tests_unit.rs"]
mod unit_tests;

use crate::common::test_helpers::{SqlCleanupGuard, unique_test_suffix};
use helpers::start_mysql_test_target;
use mind::db::backend::{
    CsvImportRequest, InspectionReportKind, IntegrityCheckMode, MaintenanceOperation,
};
use mind::db::query::{CellValue, RowLocator, TableQuery};
use mind::db::registry::DriverRegistry;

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
    assert!(
        snapshot
            .tables
            .iter()
            .any(
                |t| mind::db::schema::SchemaSnapshot::split_qualified_name(&t.name).1 == customers
            )
    );
    let orders_tbl = snapshot
        .tables
        .iter()
        .find(|t| mind::db::schema::SchemaSnapshot::split_qualified_name(&t.name).1 == orders)
        .unwrap();
    assert_eq!(orders_tbl.foreign_keys.len(), 1);
    assert_eq!(
        mind::db::schema::SchemaSnapshot::split_qualified_name(
            &orders_tbl.foreign_keys[0].referenced_table
        )
        .1,
        customers
    );
    assert!(
        snapshot
            .objects
            .iter()
            .any(|o| mind::db::schema::SchemaSnapshot::split_qualified_name(&o.name).1 == v_orders)
    );
    assert!(snapshot.objects.iter().any(|o| o.name == idx_cust));
    assert!(
        snapshot
            .objects
            .iter()
            .any(|o| mind::db::schema::SchemaSnapshot::split_qualified_name(&o.name).1 == sp_ping)
    );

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
