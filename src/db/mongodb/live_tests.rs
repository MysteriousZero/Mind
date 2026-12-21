use crate::db::backend::{
    ConnectionConfig, CsvImportRequest, InspectionReportKind, MaintenanceOperation,
};
use crate::db::query::{CellValue, RowLocator, TableQuery};
use crate::db::registry::DriverRegistry;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use testcontainers_modules::mongo::Mongo;
use testcontainers_modules::testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers_modules::testcontainers::runners::SyncRunner;
use testcontainers_modules::testcontainers::{Container, GenericImage, ImageExt};

static UNIQUE_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_test_suffix() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = UNIQUE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{:x}_{:x}_{:x}", std::process::id(), ts & 0xffff_ffff, seq)
}

struct MongoCleanupGuard {
    config: ConnectionConfig,
    collections: Vec<String>,
}

impl Drop for MongoCleanupGuard {
    fn drop(&mut self) {
        if let Ok(backend) = DriverRegistry::with_builtin_drivers().connect(&self.config) {
            for coll in &self.collections {
                let _ = backend.execute_with_params(&format!("db.{coll}.drop()"), &[]);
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

fn validate_external_mongo_database(db: &str, allow_external: bool) -> Result<(), String> {
    if !allow_external {
        return Err(
            "External MongoDB testing requires explicit opt-in: set MIND_TEST_ALLOW_EXTERNAL_DB=1 alongside MIND_TEST_MONGODB_URL / MIND_TEST_MONGODB_RS_URL.".into(),
        );
    }
    let normalized = db.trim().to_ascii_lowercase();
    if normalized.is_empty() || matches!(normalized.as_str(), "admin" | "local" | "config" | "test")
    {
        return Err(format!(
            "Refusing to run destructive live tests against system/default MongoDB database '{db}'."
        ));
    }
    if !normalized.contains("test") && !normalized.contains("mind_it") {
        return Err(format!(
            "Refusing to run live tests against non-disposable MongoDB database '{db}'. Database name must contain 'test' or 'mind_it'."
        ));
    }
    Ok(())
}

fn validate_external_mongo_uri(raw: &str, allow_external: bool) -> Result<String, String> {
    let stripped = raw
        .strip_prefix("mongodb://")
        .or_else(|| raw.strip_prefix("mongodb+srv://"))
        .ok_or_else(|| {
            "External MongoDB URL must start with mongodb:// or mongodb+srv://".to_string()
        })?;
    let authority_and_rest = if let Some((auth, rest)) = stripped.split_once('@') {
        let (raw_user, raw_pw) = auth.split_once(':').unwrap_or((auth, ""));
        let _ = pct_decode(raw_user)?;
        let _ = pct_decode(raw_pw)?;
        rest
    } else {
        stripped
    };
    let (hosts, db_and_query) = authority_and_rest.split_once('/').ok_or_else(|| {
        "External MongoDB URL must specify a disposable database name".to_string()
    })?;
    if hosts.trim().is_empty() {
        return Err("External MongoDB URL must include at least one host".to_string());
    }
    let (raw_db, _query) = db_and_query.split_once('?').unwrap_or((db_and_query, ""));
    let db = pct_decode(raw_db)?;
    validate_external_mongo_database(&db, allow_external)?;
    Ok(raw.to_string())
}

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

fn parse_require_backup_tools_value(val: Option<&str>) -> bool {
    val.map(str::trim)
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn require_backup_tools_from_env() -> bool {
    parse_require_backup_tools_value(
        std::env::var("MIND_TEST_REQUIRE_BACKUP_TOOLS")
            .ok()
            .as_deref(),
    )
}

fn has_tool(tool: &str) -> bool {
    std::process::Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn check_mongo_backup_tools_with(
    require_tools: bool,
    has_mongodump: bool,
    has_mongorestore: bool,
) -> Result<bool, String> {
    let mut missing = Vec::new();
    if !has_mongodump {
        missing.push("mongodump");
    }
    if !has_mongorestore {
        missing.push("mongorestore");
    }
    if missing.is_empty() {
        return Ok(true);
    }
    let joined = missing.join(" and ");
    if require_tools {
        Err(format!(
            "Missing required MongoDB Database Tools ({joined}) when MIND_TEST_REQUIRE_BACKUP_TOOLS=1"
        ))
    } else {
        Ok(false)
    }
}

fn should_run_mongo_backup_restore() -> bool {
    let require_tools = require_backup_tools_from_env();
    match check_mongo_backup_tools_with(
        require_tools,
        has_tool("mongodump"),
        has_tool("mongorestore"),
    ) {
        Ok(true) => true,
        Ok(false) => {
            eprintln!(
                "SKIPPED MongoDB backup/restore round-trip: mongodump/mongorestore not in PATH"
            );
            false
        }
        Err(err) => panic!("{err}"),
    }
}

fn start_mongo_test_target() -> Option<MongoTestTarget> {
    if let Ok(uri) = std::env::var("MIND_TEST_MONGODB_URL") {
        let trimmed = uri.trim();
        if !trimmed.is_empty() {
            let allow_external = std::env::var("MIND_TEST_ALLOW_EXTERNAL_DB")
                .ok()
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let validated = validate_external_mongo_uri(trimmed, allow_external)
                .expect("invalid MIND_TEST_MONGODB_URL");
            return Some(MongoTestTarget::External(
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
    let uri = format!(
        "mongodb://{host}:{port}/mind_it_db_{}?tls=false&directConnection=true",
        unique_test_suffix()
    );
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
    if should_run_mongo_backup_restore() {
        let sentinel_tag = format!("backup_sentinel_{}", unique_test_suffix());
        backend
            .insert_table_row(
                &coll,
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
                table_name: coll.clone(),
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

#[cfg(test)]
mod unit_tests {
    use super::{
        TempArtifactGuard, check_mongo_backup_tools_with, parse_require_backup_tools_value,
        unique_test_suffix, validate_external_mongo_database, validate_external_mongo_uri,
    };
    use std::collections::HashSet;

    #[test]
    fn rejects_dangerous_external_mongodb_uris() {
        assert!(validate_external_mongo_database("mind_test_db", false).is_err());
        for bad in ["", "admin", "local", "config", "test", "production", "shop"] {
            assert!(validate_external_mongo_database(bad, true).is_err());
        }
        assert!(validate_external_mongo_database("mind_test_db", true).is_ok());

        assert!(
            validate_external_mongo_uri("mongodb://localhost:27017/mind_test_db", false).is_err()
        );
        assert!(validate_external_mongo_uri("mongodb://localhost:27017/admin", true).is_err());
        assert!(validate_external_mongo_uri("mongodb://localhost:27017/production", true).is_err());
        assert!(validate_external_mongo_uri("mongodb://localhost:27017", true).is_err());
        assert!(
            validate_external_mongo_uri("mongodb://u:p%ZZ@localhost:27017/mind_test_db", true)
                .is_err()
        );
        assert!(
            validate_external_mongo_uri(
                "mongodb+srv://user%40org:p%40ss@cluster.example.net/mind_test_db?tls=true&replicaSet=rs0",
                true
            )
            .is_ok()
        );
    }

    #[test]
    fn unique_suffixes_are_distinct() {
        let mut seen = HashSet::new();
        for _ in 0..16 {
            let sfx = unique_test_suffix();
            assert!(seen.insert(sfx.clone()), "duplicate suffix {sfx}");
        }
    }

    #[test]
    fn temp_artifact_guard_cleans_up_on_panic() {
        let path =
            std::env::temp_dir().join(format!("mind_mongo_guard_{}.tmp", unique_test_suffix()));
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

    #[test]
    fn backup_tools_requirement_parses_env_values() {
        assert!(parse_require_backup_tools_value(Some("1")));
        assert!(parse_require_backup_tools_value(Some("true")));
        assert!(parse_require_backup_tools_value(Some("TRUE")));
        assert!(parse_require_backup_tools_value(Some(" True ")));
        assert!(!parse_require_backup_tools_value(None));
        assert!(!parse_require_backup_tools_value(Some("")));
        assert!(!parse_require_backup_tools_value(Some("0")));
        assert!(!parse_require_backup_tools_value(Some("false")));
    }

    #[test]
    fn backup_tools_check_enforces_mandatory_mode_and_reports_missing_tools() {
        assert_eq!(check_mongo_backup_tools_with(false, true, true), Ok(true));
        assert_eq!(check_mongo_backup_tools_with(true, true, true), Ok(true));

        assert_eq!(check_mongo_backup_tools_with(false, false, true), Ok(false));
        assert_eq!(check_mongo_backup_tools_with(false, true, false), Ok(false));
        assert_eq!(
            check_mongo_backup_tools_with(false, false, false),
            Ok(false)
        );

        let err_dump = check_mongo_backup_tools_with(true, false, true).unwrap_err();
        assert!(err_dump.contains("mongodump"), "got: {err_dump}");
        assert!(!err_dump.contains("mongorestore"), "got: {err_dump}");

        let err_restore = check_mongo_backup_tools_with(true, true, false).unwrap_err();
        assert!(err_restore.contains("mongorestore"), "got: {err_restore}");
        assert!(!err_restore.contains("mongodump"), "got: {err_restore}");

        let err_both = check_mongo_backup_tools_with(true, false, false).unwrap_err();
        assert!(err_both.contains("mongodump"), "got: {err_both}");
        assert!(err_both.contains("mongorestore"), "got: {err_both}");
    }
}
