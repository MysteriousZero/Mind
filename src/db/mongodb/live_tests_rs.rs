use super::helpers::{
    MongoCleanupGuard, TempArtifactGuard, should_run_mongo_backup_restore, unique_test_suffix,
    validate_external_mongo_uri,
};
use crate::db::backend::{ConnectionConfig, DatabaseBackend};
use crate::db::query::{CellValue, TableQuery};
use crate::db::registry::DriverRegistry;
use testcontainers_modules::testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers_modules::testcontainers::runners::SyncRunner;
use testcontainers_modules::testcontainers::{Container, GenericImage, ImageExt};

pub(super) fn verify_mongo_backup_restore(backend: &mut dyn DatabaseBackend, coll: &str) {
    if !should_run_mongo_backup_restore() {
        return;
    }
    let sentinel_tag = format!("backup_sentinel_{}", unique_test_suffix());
    backend
        .insert_table_row(
            coll,
            &[
                ("name".into(), CellValue::Text(sentinel_tag.clone())),
                ("qty".into(), CellValue::Integer(777)),
            ],
        )
        .expect("insert backup sentinel doc");
    let before = backend
        .execute_with_params(&format!("db.{coll}.countDocuments({{}})"), &[])
        .expect("count before backup");
    let expected_count = before.rows[0][0].clone();

    let backup_path = std::env::temp_dir().join(format!(
        "mind_mongo_live_{}.archive.gz",
        unique_test_suffix()
    ));
    let _backup_guard = TempArtifactGuard(backup_path.clone());
    let report = backend.backup_to(&backup_path).expect("mongodump backup");
    assert!(backup_path.is_file(), "backup archive file must exist");
    assert!(report.bytes > 0, "backup archive must be non-empty");

    backend
        .execute_with_params(&format!("db.{coll}.drop()"), &[])
        .expect("drop before restore");
    let restore = backend
        .restore_from(&backup_path)
        .expect("mongorestore restore");
    let schema = restore.schema.expect("schema snapshot after restore");
    assert!(
        schema.tables.iter().any(|t| t.name == coll),
        "restored schema missing {coll}"
    );

    let restored = backend
        .execute_with_params(&format!("db.{coll}.countDocuments({{}})"), &[])
        .expect("count after restore");
    assert_eq!(
        restored.rows[0][0], expected_count,
        "restored document count mismatch"
    );

    let sentinel_page = backend
        .fetch_table_rows(&TableQuery {
            table_name: coll.to_string(),
            limit: 5,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: Some(format!(r#"{{"name": "{sentinel_tag}"}}"#)),
            search_text: None,
        })
        .expect("fetch restored sentinel doc");
    assert_eq!(sentinel_page.result.rows.len(), 1);
    let qty_idx = sentinel_page
        .result
        .columns
        .iter()
        .position(|c| c == "qty")
        .expect("qty column in restored doc");
    assert_eq!(
        sentinel_page.result.rows[0][qty_idx],
        CellValue::Integer(777)
    );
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
            let allow_external = std::env::var("MIND_TEST_ALLOW_EXTERNAL_DB")
                .ok()
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let validated = validate_external_mongo_uri(trimmed, allow_external)
                .expect("invalid MIND_TEST_MONGODB_RS_URL");
            return Some(MongoRsTestTarget::External(
                ConnectionConfig::new("mongodb").with_param("uri", validated),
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

    let tx_uri = format!(
        "mongodb://{host}:{port}/mind_it_tx_{}?tls=false&directConnection=true",
        unique_test_suffix()
    );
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

    let coll = format!("mind_it_{}_tx", unique_test_suffix());
    let _cleanup_guard = MongoCleanupGuard {
        config: target.config().clone(),
        collections: vec![coll.clone()],
    };
    backend
        .execute_with_params(&format!("db.createCollection(\"{coll}\")"), &[])
        .expect("create tx collection");

    backend.begin_transaction().expect("begin tx");
    assert!(backend.in_transaction());
    backend
        .insert_table_row(&coll, &[("name".into(), CellValue::Text("rb".into()))])
        .expect("insert in tx");
    backend.rollback_transaction().expect("rollback tx");
    assert!(!backend.in_transaction());

    let after_rb = backend
        .execute_with_params(&format!("db.{coll}.countDocuments({{}})"), &[])
        .expect("count after rollback");
    assert_eq!(after_rb.rows[0][0], CellValue::Integer(0));

    // Transaction failure cases: nested begin and non-transactional DDL inside active TX.
    backend.begin_transaction().expect("begin failure tx");
    assert!(backend.begin_transaction().is_err());
    assert!(
        backend
            .execute_with_params(
                &format!(
                    "db.createCollection(\"mind_it_{}_bad\")",
                    unique_test_suffix()
                ),
                &[]
            )
            .is_err()
    );
    backend
        .rollback_transaction()
        .expect("rollback after failure");
    assert!(!backend.in_transaction());

    backend.begin_transaction().expect("begin commit tx");
    backend
        .insert_table_row(
            &coll,
            &[("name".into(), CellValue::Text("committed".into()))],
        )
        .expect("insert in commit tx");
    backend.commit_transaction().expect("commit tx");
    assert!(!backend.in_transaction());

    let after_commit = backend
        .execute_with_params(&format!("db.{coll}.countDocuments({{}})"), &[])
        .expect("count after commit");
    assert_eq!(after_commit.rows[0][0], CellValue::Integer(1));
}
