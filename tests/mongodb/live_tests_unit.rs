use super::helpers::{
    check_mongo_backup_tools_with, validate_external_mongo_database, validate_external_mongo_uri,
};
use crate::common::test_helpers::parse_bool_flag;

#[test]
fn rejects_dangerous_external_mongodb_uris() {
    assert!(validate_external_mongo_database("mind_test_db", false).is_err());
    for bad in ["", "admin", "local", "config", "test", "production", "shop"] {
        assert!(validate_external_mongo_database(bad, true).is_err());
    }
    assert!(validate_external_mongo_database("mind_test_db", true).is_ok());

    assert!(validate_external_mongo_uri("mongodb://localhost:27017/mind_test_db", false).is_err());
    assert!(validate_external_mongo_uri("mongodb://localhost:27017/admin", true).is_err());
    assert!(validate_external_mongo_uri("mongodb://localhost:27017/production", true).is_err());
    assert!(validate_external_mongo_uri("mongodb://localhost:27017", true).is_err());
    assert!(
        validate_external_mongo_uri("mongodb://u:p%ZZ@localhost:27017/mind_test_db", true).is_err()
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
fn backup_tools_requirement_parses_env_values() {
    assert!(parse_bool_flag(Some("1")));
    assert!(parse_bool_flag(Some("true")));
    assert!(parse_bool_flag(Some("TRUE")));
    assert!(parse_bool_flag(Some(" True ")));
    assert!(!parse_bool_flag(None));
    assert!(!parse_bool_flag(Some("")));
    assert!(!parse_bool_flag(Some("0")));
    assert!(!parse_bool_flag(Some("false")));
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
