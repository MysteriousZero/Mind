#[path = "live_tests_helpers.rs"]
mod helpers;
#[path = "live_tests_rs.rs"]
mod replica_set;
#[path = "live_tests_unit.rs"]
mod unit_tests;

use crate::common::test_helpers::unique_test_suffix;
use helpers::{MongoCleanupGuard, start_mongo_test_target};
use mind::db::backend::{CsvImportRequest, InspectionReportKind, MaintenanceOperation};
use mind::db::query::{CellValue, RowLocator, TableQuery};
use mind::db::registry::DriverRegistry;
use replica_set::verify_mongo_backup_restore;

#[test]
fn live_mongodb_data_browser_search_treats_metacharacters_as_literals() {
    let Some(target) = start_mongo_test_target() else {
        eprintln!(
            "SKIPPED MongoDB Data Browser search: set MIND_TEST_CONTAINERS=1 or configure a disposable MongoDB target"
        );
        return;
    };
    let cfg = target.config();
    let backend = DriverRegistry::with_builtin_drivers()
        .connect(cfg)
        .expect("connect live mongodb");
    let coll = format!("mind_it_{}_search", unique_test_suffix());
    let _cleanup_guard = MongoCleanupGuard {
        config: cfg.clone(),
        collections: vec![coll.clone()],
    };

    backend
        .execute_with_params(
            &format!(
                r#"db.{coll}.insertMany([
                    {{"_id": "literal", "title": "Annual REPORT.v1 archive", "visible": true}},
                    {{"_id": "wildcard-decoy", "title": "Annual REPORTXv1 archive", "visible": true}},
                    {{"_id": "hidden", "title": "Annual REPORT.v1 archive", "visible": false}}
                ])"#
            ),
            &[],
        )
        .expect("insert search fixtures");

    let mut query = TableQuery {
        table_name: coll,
        limit: 10,
        offset: 0,
        sort_column: None,
        sort_direction: None,
        filter_where: None,
        search_text: Some("  report.v1  ".into()),
    };
    let page = backend
        .fetch_table_rows(&query)
        .expect("search for literal text without a filter");
    assert_eq!(page.total_rows, 2);
    assert_eq!(page.result.rows.len(), 2);

    query.filter_where = Some(r#"{"visible": true}"#.into());
    let page = backend
        .fetch_table_rows(&query)
        .expect("combine literal search with an explicit filter");
    assert_eq!(page.total_rows, 1);
    let id_column = page
        .result
        .columns
        .iter()
        .position(|column| column == "_id")
        .expect("result contains the document ID");
    assert_eq!(page.result.rows.len(), 1);
    assert_eq!(
        page.result.rows[0][id_column],
        CellValue::Text("literal".into())
    );
}

#[test]
fn live_mongodb_end_to_end_suite() {
    let Some(target) = start_mongo_test_target() else {
        return;
    };
    let cfg = target.config();

    let registry = DriverRegistry::with_builtin_drivers();
    let mut backend = registry.connect(cfg).expect("connect live mongodb");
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

    // Collection setup & CRUD (unique collection name + RAII Drop cleanup).
    let coll = format!("mind_it_{}_items", unique_test_suffix());
    let _cleanup_guard = MongoCleanupGuard {
        config: cfg.clone(),
        collections: vec![coll.clone()],
    };
    backend
        .execute_with_params(&format!("db.createCollection(\"{coll}\")"), &[])
        .expect("create collection");

    backend
        .insert_table_row(
            &coll,
            &[
                ("name".into(), CellValue::Text("alpha".into())),
                ("qty".into(), CellValue::Integer(5)),
            ],
        )
        .expect("insert doc");

    let page = backend
        .fetch_table_rows(&TableQuery {
            table_name: coll.clone(),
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
            .update_table_cell(&coll, &loc, "_id", &CellValue::Text("new_id".into()))
            .is_err()
    );

    let (updated, _) = backend
        .update_table_cell(&coll, &loc, "qty", &CellValue::Integer(9))
        .expect("update doc field");
    assert!(!updated.is_empty());

    // Error handling: invalid MQL syntax & duplicate collection creation.
    assert!(backend.execute_with_params("db.users.find({", &[]).is_err());
    if let Err(err) = backend.execute_with_params(&format!("db.createCollection(\"{coll}\")"), &[])
    {
        assert!(
            err.to_string().contains("NamespaceExists"),
            "unexpected error recreating collection with identical options: {err}"
        );
    }
    assert!(
        backend
            .execute_with_params(
                &format!(r#"db.createCollection("{coll}", {{"capped": true, "size": 4096}})"#),
                &[]
            )
            .is_err()
    );

    // 24-hex string _id must not be coerced to ObjectId, and dotted fields must be rejected.
    let hex_str_id = "507f1f77bcf86cd799439011";
    backend
        .insert_table_row(
            &coll,
            &[
                ("_id".into(), CellValue::Text(hex_str_id.into())),
                ("name".into(), CellValue::Text("hex-str".into())),
                ("qty".into(), CellValue::Integer(1)),
            ],
        )
        .expect("insert 24-hex string _id doc");
    backend
        .insert_table_row(
            &coll,
            &[
                (
                    "_id".into(),
                    CellValue::Text(format!(r#"{{"$oid":"{hex_str_id}"}}"#)),
                ),
                ("name".into(), CellValue::Text("hex-oid".into())),
                ("qty".into(), CellValue::Integer(2)),
            ],
        )
        .expect("insert ObjectId _id doc with same 24-hex spelling");
    assert!(
        backend
            .update_table_cell(&coll, &loc, "a.b", &CellValue::Text("bad".into()))
            .is_err()
    );

    // Pagination & Aggregation.
    backend
        .execute_with_params(
            &format!(
                r#"db.{coll}.insertMany([
                    {{"name": "gamma", "qty": 20}},
                    {{"name": "delta", "qty": 30}},
                    {{"name": "epsilon", "qty": 40}}
                ])"#
            ),
            &[],
        )
        .expect("insertMany for pagination");

    let page1 = backend
        .fetch_table_rows(&TableQuery {
            table_name: coll.clone(),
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
            table_name: coll.clone(),
            limit: 2,
            offset: 2,
            sort_column: Some("qty".into()),
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })
        .expect("fetch page 2");
    assert_eq!(page1.total_rows, 6);
    assert_eq!(page1.result.rows.len(), 2);
    assert_eq!(page2.result.rows.len(), 2);

    let agg = backend
        .execute_with_params(
            &format!(
                r#"db.{coll}.aggregate([
                    {{"$match": {{"qty": {{"$gte": 10}}}}}},
                    {{"$group": {{"_id": null, "total": {{"$sum": "$qty"}}}}}}
                ])"#
            ),
            &[],
        )
        .expect("aggregate");
    assert_eq!(agg.rows.len(), 1);

    let distinct = backend
        .execute_with_params(&format!(r#"db.{coll}.distinct("name", {{}})"#), &[])
        .expect("distinct");
    assert_eq!(distinct.rows.len(), 6);

    // Delete 24-hex string _id row using its preserved locator without touching the ObjectId doc.
    let hex_page = backend
        .fetch_table_rows(&TableQuery {
            table_name: coll.clone(),
            limit: 5,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: Some(r#"{"_id": "507f1f77bcf86cd799439011"}"#.into()),
            search_text: None,
        })
        .expect("fetch hex-str doc");
    assert_eq!(hex_page.result.rows.len(), 1);
    assert_eq!(hex_page.row_locators.len(), 1);
    let hex_loc = hex_page.row_locators[0].clone().expect("hex_loc");
    backend
        .delete_table_row(&coll, &hex_loc)
        .expect("delete 24-hex string _id doc");

    let oid_page = backend
        .fetch_table_rows(&TableQuery {
            table_name: coll.clone(),
            limit: 5,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: Some(r#"{"_id": {"$oid": "507f1f77bcf86cd799439011"}}"#.into()),
            search_text: None,
        })
        .expect("fetch ObjectId doc");
    assert_eq!(oid_page.result.rows.len(), 1);
    assert_eq!(oid_page.row_locators.len(), 1);
    let oid_loc = oid_page.row_locators[0].clone().expect("oid_loc");
    backend
        .delete_table_row(&coll, &oid_loc)
        .expect("delete ObjectId doc");

    // Schema inference & indexes.
    backend
        .execute_with_params(&format!(r#"db.{coll}.createIndex({{"name": 1}})"#), &[])
        .expect("create index");
    let snapshot = backend.load_schema_snapshot().expect("schema");
    assert!(snapshot.tables.iter().any(|t| t.name == coll));

    // CSV import & stats.
    let csv = backend
        .import_csv(&CsvImportRequest {
            table_name: coll.clone(),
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
        backend.delete_table_row(&coll, &loc).expect("delete doc");
    }

    // Backup & restore round-trip (mandatory when MIND_TEST_REQUIRE_BACKUP_TOOLS=1).
    verify_mongo_backup_restore(&mut *backend, &coll);

    // On standalone servers, begin_transaction() must fail cleanly without leaving in_transaction() true.
    if let Err(err) = backend.begin_transaction() {
        assert!(!backend.in_transaction());
        let msg = err.to_string();
        assert!(
            msg.contains("replica set") || msg.contains("transaction"),
            "unexpected transaction error on standalone: {msg}"
        );
    } else {
        let _ = backend.rollback_transaction();
    }
}
