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

    // Error handling: invalid MQL syntax & duplicate collection creation.
    assert!(backend.execute_with_params("db.users.find({", &[]).is_err());
    backend
        .execute_with_params("db.createCollection(\"mind_test_items\")", &[])
        .expect("recreating collection with identical options succeeds");
    assert!(
        backend
            .execute_with_params(
                r#"db.createCollection("mind_test_items", {"capped": true, "size": 4096})"#,
                &[]
            )
            .is_err()
    );

    // 24-hex string _id must not be coerced to ObjectId, and dotted fields must be rejected.
    let hex_str_id = "507f1f77bcf86cd799439011";
    backend
        .insert_table_row(
            "mind_test_items",
            &[
                ("_id".into(), CellValue::Text(hex_str_id.into())),
                ("name".into(), CellValue::Text("hex-str".into())),
                ("qty".into(), CellValue::Integer(1)),
            ],
        )
        .expect("insert 24-hex string _id doc");
    assert!(
        backend
            .update_table_cell(
                "mind_test_items",
                &loc,
                "a.b",
                &CellValue::Text("bad".into())
            )
            .is_err()
    );

    // Pagination & Aggregation.
    backend
        .execute_with_params(
            r#"db.mind_test_items.insertMany([
                {"name": "gamma", "qty": 20},
                {"name": "delta", "qty": 30},
                {"name": "epsilon", "qty": 40}
            ])"#,
            &[],
        )
        .expect("insertMany for pagination");

    let page1 = backend
        .fetch_table_rows(&TableQuery {
            table_name: "mind_test_items".into(),
            limit: 2,
            offset: 0,
            sort_column: Some("qty".into()),
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })
        .expect("fetch page 1");
    let page2 = backend
        .fetch_table_rows(&TableQuery {
            table_name: "mind_test_items".into(),
            limit: 2,
            offset: 2,
            sort_column: Some("qty".into()),
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })
        .expect("fetch page 2");
    assert_eq!(page1.total_rows, 5);
    assert_eq!(page1.result.rows.len(), 2);
    assert_eq!(page2.result.rows.len(), 2);

    let agg = backend
        .execute_with_params(
            r#"db.mind_test_items.aggregate([
                {"$match": {"qty": {"$gte": 10}}},
                {"$group": {"_id": null, "total": {"$sum": "$qty"}}}
            ])"#,
            &[],
        )
        .expect("aggregate");
    assert_eq!(agg.rows.len(), 1);

    let distinct = backend
        .execute_with_params(r#"db.mind_test_items.distinct("name", {})"#, &[])
        .expect("distinct");
    assert_eq!(distinct.rows.len(), 5);

    // Delete 24-hex string _id row using its preserved locator.
    let hex_page = backend
        .fetch_table_rows(&TableQuery {
            table_name: "mind_test_items".into(),
            limit: 5,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: Some(r#"{"_id": "507f1f77bcf86cd799439011"}"#.into()),
            search_text: None,
        })
        .expect("fetch hex-str doc");
    let hex_loc = hex_page.row_locators[0].clone().expect("hex_loc");
    backend
        .delete_table_row("mind_test_items", &hex_loc)
        .expect("delete 24-hex string _id doc");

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
