use crate::db::backend::{
    ConnectionConfig, CsvImportRequest, InspectionReportKind, MaintenanceOperation,
};
use crate::db::query::{CellValue, RowLocator, TableQuery};
use crate::db::registry::DriverRegistry;

fn mongo_test_config() -> Option<ConnectionConfig> {
    let uri = std::env::var("MIND_TEST_MONGODB_URL").ok()?;
    Some(ConnectionConfig::new("mongodb").with_param("uri", uri))
}

#[test]
fn live_mongodb_end_to_end_suite() {
    let Some(cfg) = mongo_test_config() else {
        return;
    };

    let registry = DriverRegistry::with_builtin_drivers();
    let backend = registry.connect(&cfg).expect("connect live mongodb");
    assert_eq!(backend.driver_id(), "mongodb");

    // Non-empty SQL bind params must be explicitly rejected.
    assert!(
        backend
            .execute_with_params("db.users.find({})", &[CellValue::Integer(1)])
            .is_err()
    );

    // SQL maintenance ops must return UnsupportedOperation.
    assert!(
        backend
            .run_maintenance(&MaintenanceOperation::Vacuum { target: None })
            .is_err()
    );

    // Collection setup & CRUD.
    let _ = backend.execute_with_params("db.mind_test_items.drop()", &[]);
    backend
        .execute_with_params("db.createCollection(\"mind_test_items\")", &[])
        .expect("create collection");

    backend
        .insert_table_row(
            "mind_test_items",
            &[
                ("name".into(), CellValue::Text("alpha".into())),
                ("qty".into(), CellValue::Integer(5)),
            ],
        )
        .expect("insert doc");

    let page = backend
        .fetch_table_rows(&TableQuery {
            table_name: "mind_test_items".into(),
            limit: 20,
            offset: 0,
            sort_column: Some("qty".into()),
            sort_direction: None,
            filter_where: Some(r#"{"name": "alpha"}"#.into()),
            search_text: None,
        })
        .expect("fetch docs");
    assert_eq!(page.total_rows, 1);
    let loc = page.row_locators[0].clone().expect("_id locator");

    // _id must be immutable.
    assert!(
        backend
            .update_table_cell(
                "mind_test_items",
                &loc,
                "_id",
                &CellValue::Text("new_id".into())
            )
            .is_err()
    );

    let (updated, _) = backend
        .update_table_cell("mind_test_items", &loc, "qty", &CellValue::Integer(9))
        .expect("update doc field");
    assert!(!updated.is_empty());

    // Schema inference & indexes.
    backend
        .execute_with_params(r#"db.mind_test_items.createIndex({"name": 1})"#, &[])
        .expect("create index");
    let snapshot = backend.load_schema_snapshot().expect("schema");
    assert!(snapshot.tables.iter().any(|t| t.name == "mind_test_items"));

    // CSV import & stats.
    let csv = backend
        .import_csv(&CsvImportRequest {
            table_name: "mind_test_items".into(),
            create_table: false,
            columns: vec![
                ("name".into(), "TEXT".into()),
                ("qty".into(), "INTEGER".into()),
            ],
            rows: vec![vec![CellValue::Text("beta".into()), CellValue::Integer(12)]],
        })
        .expect("csv import");
    assert_eq!(csv.rows_imported, 1);

    let stats = backend
        .inspect_stats(InspectionReportKind::DatabaseSize)
        .expect("dbStats");
    assert!(!stats.result.rows.is_empty());

    if let RowLocator::PrimaryKey(_) = loc {
        backend
            .delete_table_row("mind_test_items", &loc)
            .expect("delete doc");
    }
    let _ = backend.execute_with_params("db.mind_test_items.drop()", &[]);
}
