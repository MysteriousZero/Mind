use super::bson_conv::{cell_to_bson, cell_to_typed_bson, docs_to_query_result};
use super::connection::parse_cursor_batch;
use super::parser::{DEFAULT_FIND_LIMIT, MAX_FIND_LIMIT, MongoCommand, parse_mongo_command};
use super::table_ops::{build_id_locator, extract_id_bson, validate_inline_field_name};
use super::tls::{MongoTlsMode, build_mongo_tls, uri_specifies_tls};
use super::uri::{apply_driver_options, build_mongo_uri};
use crate::db::backend::ConnectionConfig;
use crate::db::query::{CellValue, RowLocator};
use mongodb::bson::{Binary, Bson, Decimal128, doc, oid::ObjectId, spec::BinarySubtype};
use mongodb::options::ClientOptions;
use std::str::FromStr;

#[test]
fn parses_complex_nested_mql_commands_and_chains() {
    let cmd = parse_mongo_command(
        r#"
        // Find active users with commas in strings and escaped quotes
        db.users.find(
            { status: "active, \"verified\"", tags: ["a", "b"], age: { "$gte": NumberInt(18) } },
            { name: 1, email: 1 }
        ).sort({ createdAt: -1 }).skip(10).limit(50);
        "#,
    )
    .unwrap();

    match cmd {
        MongoCommand::Find {
            collection,
            filter,
            projection,
            sort,
            skip,
            limit,
        } => {
            assert_eq!(collection, "users");
            assert_eq!(filter.get_str("status").unwrap(), "active, \"verified\"");
            assert!(projection.is_some());
            assert_eq!(sort.unwrap().get_i32("createdAt").unwrap(), -1);
            assert_eq!(skip, Some(10));
            assert_eq!(limit, 50);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let default_find = parse_mongo_command("db.users.find()").unwrap();
    assert!(matches!(
        default_find,
        MongoCommand::Find {
            limit: DEFAULT_FIND_LIMIT,
            ..
        }
    ));

    assert!(parse_mongo_command("db.users.estimatedDocumentCount()").is_ok());
    assert!(parse_mongo_command(r#"db.users.distinct("role", { active: true })"#).is_ok());
    assert!(parse_mongo_command(r#"db.users.explain("executionStats").find({ a: 1 })"#).is_ok());
    assert!(parse_mongo_command(r#"db.createCollection("events", { capped: true })"#).is_ok());
    assert!(parse_mongo_command("db.events.drop()").is_ok());
    assert!(parse_mongo_command(r#"db.events.renameCollection("events_v2")"#).is_ok());
    assert!(parse_mongo_command(r#"db.users.createIndex({ email: 1 }, { unique: true })"#).is_ok());
    assert!(parse_mongo_command(r#"db.users.dropIndex("email_1")"#).is_ok());
}

#[test]
fn rejects_invalid_and_incomplete_mql_commands() {
    assert!(parse_mongo_command("").is_err());
    assert!(parse_mongo_command("SELECT * FROM users;").is_err());
    assert!(parse_mongo_command("db.users.find({").is_err());
    assert!(parse_mongo_command("db.users.find().limit(0)").is_err());
    assert!(
        parse_mongo_command(&format!("db.users.find().limit({})", MAX_FIND_LIMIT + 1)).is_err()
    );
    assert!(parse_mongo_command("db.users.find().skip(-1)").is_err());
    assert!(parse_mongo_command("db.users.unknownMethod()").is_err());
    assert!(parse_mongo_command("db.users.find() trailing").is_err());
}

#[test]
fn applies_driver_options_and_rejects_invalid_values() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let cfg = ConnectionConfig::new("mongodb")
        .with_param("host", "localhost")
        .with_param("user", "alice")
        .with_param("password", "secret")
        .with_param("replicaSet", "rs0")
        .with_param("directConnection", "false")
        .with_param("readPreference", "secondaryPreferred")
        .with_param("authMechanism", "SCRAM-SHA-256")
        .with_param("connectTimeoutMS", "5000")
        .with_param("maxPoolSize", "10");

    let uri = build_mongo_uri(&cfg).unwrap();
    let mut opts = rt
        .block_on(async { ClientOptions::parse(&uri).await })
        .unwrap();
    apply_driver_options(&mut opts, &cfg).unwrap();
    assert_eq!(opts.repl_set_name.as_deref(), Some("rs0"));
    assert_eq!(opts.direct_connection, Some(false));
    assert_eq!(opts.max_pool_size, Some(10));

    let bad_rp = cfg.clone().with_param("readPreference", "bogus");
    assert!(apply_driver_options(&mut opts, &bad_rp).is_err());

    let bad_mech = cfg.with_param("authMechanism", "KERBEROS_BOGUS");
    assert!(apply_driver_options(&mut opts, &bad_mech).is_err());
}

#[test]
fn preserves_decimal128_and_nested_bson_on_edit() {
    let dec = Decimal128::from_str("99.95").unwrap();
    let edited = cell_to_typed_bson(
        &CellValue::Text("100.50".into()),
        Some(&Bson::Decimal128(dec)),
    )
    .unwrap();
    assert_eq!(
        edited,
        Bson::Decimal128(Decimal128::from_str("100.50").unwrap())
    );

    let nested = cell_to_typed_bson(
        &CellValue::Text(r#"{"city":"NYC","zip":10001}"#.into()),
        Some(&Bson::Document(doc! { "city": "LA" })),
    )
    .unwrap();
    assert!(matches!(nested, Bson::Document(_)));

    let arr = cell_to_typed_bson(
        &CellValue::Text(r#"["x","y"]"#.into()),
        Some(&Bson::Array(vec![])),
    )
    .unwrap();
    assert!(matches!(arr, Bson::Array(_)));

    let oid = ObjectId::new();
    let res = docs_to_query_result(&[doc! { "_id": oid, "items": [1_i32, 2_i64] }], None);
    assert_eq!(res.rows[0][0], CellValue::Text(oid.to_hex()));
    assert_eq!(
        res.rows[0][1],
        CellValue::Text(r#"[{"$numberInt":"1"},{"$numberLong":"2"}]"#.into())
    );
    let roundtrip_arr = cell_to_typed_bson(&res.rows[0][1], Some(&Bson::Array(vec![]))).unwrap();
    assert_eq!(
        roundtrip_arr,
        Bson::Array(vec![Bson::Int32(1), Bson::Int64(2)])
    );

    let doc_res = docs_to_query_result(&[doc! { "nested": { "i32": 1_i32, "i64": 1_i64 } }], None);
    let roundtrip_doc =
        cell_to_typed_bson(&doc_res.rows[0][0], Some(&Bson::Document(doc! {}))).unwrap();
    assert_eq!(
        roundtrip_doc,
        Bson::Document(doc! { "i32": 1_i32, "i64": 1_i64 })
    );
}

#[test]
fn preserves_string_vs_objectid_locators_and_rejects_dotted_fields() {
    let hex = "507f1f77bcf86cd799439011";
    let oid = ObjectId::parse_str(hex).unwrap();

    let str_loc = build_id_locator(&Bson::String(hex.into()));
    let oid_loc = build_id_locator(&Bson::ObjectId(oid));
    assert_eq!(extract_id_bson(&str_loc).unwrap(), Bson::String(hex.into()));
    assert_eq!(extract_id_bson(&oid_loc).unwrap(), Bson::ObjectId(oid));

    let fallback_hex = RowLocator::PrimaryKey(vec![("_id".into(), CellValue::Text(hex.into()))]);
    assert_eq!(
        extract_id_bson(&fallback_hex).unwrap(),
        Bson::String(hex.into())
    );
    assert_eq!(
        cell_to_bson(&CellValue::Text(hex.into())).unwrap(),
        Bson::String(hex.into())
    );
    assert_eq!(
        cell_to_bson(&CellValue::Text(format!(r#"{{"$oid":"{hex}"}}"#))).unwrap(),
        Bson::ObjectId(oid)
    );

    assert!(validate_inline_field_name("profile.email").is_err());
    assert!(validate_inline_field_name("$set").is_err());
    assert!(validate_inline_field_name("email").is_ok());

    // Ordinary string _id
    let plain_str = Bson::String("user-abc-123".into());
    assert_eq!(
        extract_id_bson(&build_id_locator(&plain_str)).unwrap(),
        plain_str
    );

    // Int32 and Int64 _id
    let i32_id = Bson::Int32(42);
    let i64_id = Bson::Int64(42);
    assert_eq!(extract_id_bson(&build_id_locator(&i32_id)).unwrap(), i32_id);
    assert_eq!(extract_id_bson(&build_id_locator(&i64_id)).unwrap(), i64_id);

    // UUID / Binary _id
    let uuid_id = Bson::Binary(Binary {
        subtype: BinarySubtype::Uuid,
        bytes: vec![0x01; 16],
    });
    assert_eq!(
        extract_id_bson(&build_id_locator(&uuid_id)).unwrap(),
        uuid_id
    );

    // Composite / document-valued _id
    let comp_id = Bson::Document(doc! { "tenant": "acme", "seq": 7_i64 });
    assert_eq!(
        extract_id_bson(&build_id_locator(&comp_id)).unwrap(),
        comp_id
    );

    // Malformed _id_extjson must error rather than falling back to a different BSON type
    let bad_loc = RowLocator::PrimaryKey(vec![
        ("_id".into(), CellValue::Text(hex.into())),
        ("_id_extjson".into(), CellValue::Text("{not-json".into())),
    ]);
    assert!(extract_id_bson(&bad_loc).is_err());
}

#[test]
fn tls_defaults_and_uri_tls_detection_work_for_remote_and_srv() {
    let srv = ConnectionConfig::new("mongodb")
        .with_param("host", "localhost")
        .with_param("uri", "mongodb+srv://cluster0.example.net/app");
    assert!(uri_specifies_tls(srv.param("uri").unwrap()));
    assert_eq!(
        MongoTlsMode::default_for_config(&srv),
        MongoTlsMode::Require
    );

    let remote_host = ConnectionConfig::new("mongodb").with_param("host", "mongo.prod.internal");
    assert_eq!(
        MongoTlsMode::default_for_config(&remote_host),
        MongoTlsMode::Require
    );

    let remote_uri_no_tls_param =
        ConnectionConfig::new("mongodb").with_param("uri", "mongodb://mongodb:27017/mind_test");
    assert!(!uri_specifies_tls(
        remote_uri_no_tls_param.param("uri").unwrap()
    ));
    assert!(build_mongo_tls(&remote_uri_no_tls_param).unwrap().is_some());

    let ci_uri_explicit_no_tls = ConnectionConfig::new("mongodb")
        .with_param("uri", "mongodb://mongodb:27017/mind_test?tls=false");
    assert!(uri_specifies_tls(
        ci_uri_explicit_no_tls.param("uri").unwrap()
    ));
    assert!(build_mongo_tls(&ci_uri_explicit_no_tls).unwrap().is_none());
}

#[test]
fn parses_valid_and_rejects_malformed_cursor_batches() {
    let valid_first = doc! {
        "cursor": {
            "id": 99_i64,
            "ns": "app.orders.2026",
            "firstBatch": [ { "a": 1 }, { "a": 2 } ]
        }
    };
    let (docs, id, coll) = parse_cursor_batch(&valid_first, "firstBatch").unwrap();
    assert_eq!(docs.len(), 2);
    assert_eq!(id, 99);
    assert_eq!(coll, "orders.2026");

    let missing_next = doc! { "cursor": { "id": 0_i64, "ns": "app.orders" } };
    assert!(parse_cursor_batch(&missing_next, "nextBatch").is_err());

    let missing_cursor = doc! { "ok": 1 };
    assert!(parse_cursor_batch(&missing_cursor, "nextBatch").is_err());

    let missing_ns = doc! { "cursor": { "id": 12_i64, "firstBatch": [] } };
    assert!(parse_cursor_batch(&missing_ns, "firstBatch").is_err());

    let bad_entry = doc! {
        "cursor": { "id": 0_i64, "ns": "app.orders", "firstBatch": [ "not-a-doc" ] }
    };
    assert!(parse_cursor_batch(&bad_entry, "firstBatch").is_err());
}

#[test]
fn parses_admin_command_separately_and_distinguishes_connection_keys_by_user() {
    let admin = parse_mongo_command(r#"db.adminCommand({"serverStatus": 1})"#).unwrap();
    assert!(matches!(
        admin,
        MongoCommand::RunCommand { admin: true, .. }
    ));

    let local = parse_mongo_command(r#"db.runCommand({"ping": 1})"#).unwrap();
    assert!(matches!(
        local,
        MongoCommand::RunCommand { admin: false, .. }
    ));

    let c1 = ConnectionConfig::new("mongodb")
        .with_param("host", "db.local")
        .with_param("port", "27017")
        .with_param("database", "app")
        .with_param("user", "alice");
    let c2 = ConnectionConfig::new("mongodb")
        .with_param("host", "db.local")
        .with_param("port", "27017")
        .with_param("database", "app")
        .with_param("user", "bob");
    assert_ne!(c1.connection_key(), c2.connection_key());
}

#[test]
fn connect_to_unreachable_mongodb_reports_actionable_error_without_leaking_secret() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let unused_port = listener.local_addr().unwrap().port();
    drop(listener);

    let cfg = ConnectionConfig::new("mongodb")
        .with_param("host", "127.0.0.1")
        .with_param("port", unused_port.to_string())
        .with_param("database", "app")
        .with_param("user", "alice")
        .with_param("password", "super-secret-pw")
        .with_param("directConnection", "true")
        .with_param("connectTimeoutMS", "150")
        .with_param("serverSelectionTimeoutMS", "150");

    let registry = crate::db::registry::DriverRegistry::with_builtin_drivers();
    let err = match registry.connect(&cfg) {
        Ok(_) => panic!("expected connection to unused port to fail"),
        Err(err) => err,
    };
    let msg = err.to_string();
    assert!(msg.contains("MongoDB connection failed"), "got: {msg}");
    assert!(!msg.contains("super-secret-pw"));
}
