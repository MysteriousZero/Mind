use super::super::bson_conv::cell_to_bson;
use super::super::connection::parse_cursor_batch;
use super::super::parser::{MongoCommand, parse_mongo_command};
use super::super::table_ops::{build_id_locator, extract_id_bson, validate_inline_field_name};
use super::super::tls::{MongoTlsMode, build_mongo_tls, uri_specifies_tls};
use crate::db::backend::ConnectionConfig;
use crate::db::query::{CellValue, RowLocator};
use mongodb::bson::{Binary, Bson, doc, oid::ObjectId, spec::BinarySubtype};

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
