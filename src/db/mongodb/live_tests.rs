use crate::db::backend::{
    ConnectionConfig, CsvImportRequest, InspectionReportKind, MaintenanceOperation,
};
use crate::db::query::{CellValue, RowLocator, TableQuery};
use crate::db::registry::DriverRegistry;
use testcontainers_modules::mongo::Mongo;
use testcontainers_modules::testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers_modules::testcontainers::runners::SyncRunner;
use testcontainers_modules::testcontainers::{Container, GenericImage, ImageExt};

enum MongoTestTarget {
    External(ConnectionConfig),
    Container {
        _container: Box<Container<Mongo>>,
        config: ConnectionConfig,
    },
}

impl MongoTestTarget {
    fn config(&self) -> &ConnectionConfig {
        match self {
            Self::External(cfg) => cfg,
            Self::Container { config, .. } => config,
        }
    }
}

fn start_mongo_test_target() -> Option<MongoTestTarget> {
    if let Ok(uri) = std::env::var("MIND_TEST_MONGODB_URL") {
        let trimmed = uri.trim();
        if !trimmed.is_empty() {
            return Some(MongoTestTarget::External(
                ConnectionConfig::new("mongodb").with_param("uri", trimmed),
            ));
        }
    }

    let use_containers = std::env::var("MIND_TEST_CONTAINERS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !use_containers {
        return None;
    }

    let container = Mongo::default()
        .with_tag("7")
        .start()
        .expect("start MongoDB 7 testcontainer (ensure Docker or Podman socket is running)");
    let host = container
        .get_host()
        .expect("get MongoDB container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(27017)
        .expect("get MongoDB container mapped port");
    let uri = format!("mongodb://{host}:{port}/mind_test?tls=false&directConnection=true");
    let config = ConnectionConfig::new("mongodb").with_param("uri", uri);
    Some(MongoTestTarget::Container {
        _container: Box::new(container),
        config,
    })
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
    if let Err(err) = backend.execute_with_params("db.createCollection(\"mind_test_items\")", &[]) {
        assert!(
            err.to_string().contains("NamespaceExists"),
            "unexpected error recreating collection with identical options: {err}"
        );
    }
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
    backend
        .insert_table_row(
            "mind_test_items",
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
    assert_eq!(page1.total_rows, 6);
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
    assert_eq!(distinct.rows.len(), 6);

    // Delete 24-hex string _id row using its preserved locator without touching the ObjectId doc.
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
    assert_eq!(hex_page.result.rows.len(), 1);
    assert_eq!(hex_page.row_locators.len(), 1);
    let hex_loc = hex_page.row_locators[0].clone().expect("hex_loc");
    backend
        .delete_table_row("mind_test_items", &hex_loc)
        .expect("delete 24-hex string _id doc");

    let oid_page = backend
        .fetch_table_rows(&TableQuery {
            table_name: "mind_test_items".into(),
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
        .delete_table_row("mind_test_items", &oid_loc)
        .expect("delete ObjectId doc");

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

    // Backup & restore round-trip when MongoDB Database Tools are installed.
    if std::process::Command::new("mongodump")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
        && std::process::Command::new("mongorestore")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        let backup_path = std::env::temp_dir().join("mind_live_mongo_backup.archive.gz");
        let _ = std::fs::remove_file(&backup_path);
        let report = backend.backup_to(&backup_path).expect("mongodump backup");
        assert!(report.bytes > 0);
        backend
            .execute_with_params("db.mind_test_items.drop()", &[])
            .expect("drop before restore");
        backend
            .restore_from(&backup_path)
            .expect("mongorestore restore");
        let restored = backend
            .execute_with_params("db.mind_test_items.countDocuments({})", &[])
            .expect("count after restore");
        assert_ne!(restored.rows[0][0], CellValue::Integer(0));
        let _ = std::fs::remove_file(&backup_path);
    }

    let _ = backend.execute_with_params("db.mind_test_items.drop()", &[]);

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

enum MongoRsTestTarget {
    External(ConnectionConfig),
    Container {
        _container: Box<Container<GenericImage>>,
        config: ConnectionConfig,
    },
}

impl MongoRsTestTarget {
    fn config(&self) -> &ConnectionConfig {
        match self {
            Self::External(cfg) => cfg,
            Self::Container { config, .. } => config,
        }
    }
}

fn start_mongo_rs_test_target() -> Option<MongoRsTestTarget> {
    if let Ok(uri) = std::env::var("MIND_TEST_MONGODB_RS_URL") {
        let trimmed = uri.trim();
        if !trimmed.is_empty() {
            return Some(MongoRsTestTarget::External(
                ConnectionConfig::new("mongodb").with_param("uri", trimmed),
            ));
        }
    }

    let use_containers = std::env::var("MIND_TEST_CONTAINERS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !use_containers {
        return None;
    }

    let container = GenericImage::new("mongo", "7")
        .with_exposed_port(27017.tcp())
        .with_wait_for(WaitFor::message_on_stdout("Waiting for connections"))
        .with_cmd(["mongod", "--replSet", "rs0", "--bind_ip_all"])
        .start()
        .expect("start MongoDB 7 replica-set testcontainer");
    let host = container
        .get_host()
        .expect("get MongoDB RS container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(27017)
        .expect("get MongoDB RS container mapped port");

    let admin_uri = format!("mongodb://{host}:{port}/admin?tls=false&directConnection=true");
    let registry = DriverRegistry::with_builtin_drivers();
    let admin_backend = registry
        .connect(&ConnectionConfig::new("mongodb").with_param("uri", admin_uri))
        .expect("connect to RS container for replSetInitiate");

    let _ = admin_backend.execute_with_params(
        r#"db.adminCommand({"replSetInitiate": {"_id": "rs0", "members": [{"_id": 0, "host": "127.0.0.1:27017"}]}})"#,
        &[],
    );

    let mut elected = false;
    for _ in 0..30 {
        if let Ok(res) = admin_backend.execute_with_params(r#"db.adminCommand({"hello": 1})"#, &[])
            && let Some(idx) = res.columns.iter().position(|c| c == "isWritablePrimary")
            && res
                .rows
                .first()
                .and_then(|r| r.get(idx))
                .is_some_and(|v| v.display_text() == "true")
        {
            elected = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    assert!(
        elected,
        "MongoDB single-node replica set did not become primary in time"
    );

    let tx_uri = format!("mongodb://{host}:{port}/mind_tx_test?tls=false&directConnection=true");
    Some(MongoRsTestTarget::Container {
        _container: Box::new(container),
        config: ConnectionConfig::new("mongodb").with_param("uri", tx_uri),
    })
}

#[test]
fn live_mongodb_replica_set_transactions_suite() {
    let Some(target) = start_mongo_rs_test_target() else {
        eprintln!(
            "SKIPPED live_mongodb_replica_set_transactions_suite: set MIND_TEST_CONTAINERS=1 or MIND_TEST_MONGODB_RS_URL"
        );
        return;
    };
    let registry = DriverRegistry::with_builtin_drivers();
    let backend = registry
        .connect(target.config())
        .expect("connect mongodb replica set");

    let _ = backend.execute_with_params("db.mind_tx_items.drop()", &[]);
    backend
        .execute_with_params("db.createCollection(\"mind_tx_items\")", &[])
        .expect("create tx collection");

    backend.begin_transaction().expect("begin tx");
    assert!(backend.in_transaction());
    backend
        .insert_table_row(
            "mind_tx_items",
            &[("name".into(), CellValue::Text("rb".into()))],
        )
        .expect("insert in tx");
    backend.rollback_transaction().expect("rollback tx");
    assert!(!backend.in_transaction());

    let after_rb = backend
        .execute_with_params("db.mind_tx_items.countDocuments({})", &[])
        .expect("count after rollback");
    assert_eq!(after_rb.rows[0][0], CellValue::Integer(0));

    // Transaction failure cases: nested begin and non-transactional DDL inside active TX.
    backend.begin_transaction().expect("begin failure tx");
    assert!(backend.begin_transaction().is_err());
    assert!(
        backend
            .execute_with_params("db.createCollection(\"bad_in_tx\")", &[])
            .is_err()
    );
    backend
        .rollback_transaction()
        .expect("rollback after failure");
    assert!(!backend.in_transaction());

    backend.begin_transaction().expect("begin commit tx");
    backend
        .insert_table_row(
            "mind_tx_items",
            &[("name".into(), CellValue::Text("committed".into()))],
        )
        .expect("insert in commit tx");
    backend.commit_transaction().expect("commit tx");
    assert!(!backend.in_transaction());

    let after_commit = backend
        .execute_with_params("db.mind_tx_items.countDocuments({})", &[])
        .expect("count after commit");
    assert_eq!(after_commit.rows[0][0], CellValue::Integer(1));
    let _ = backend.execute_with_params("db.mind_tx_items.drop()", &[]);
}
