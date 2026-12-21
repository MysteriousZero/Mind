use super::helpers::{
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
fn unique_suffixes_are_distinct() {
    let mut seen = HashSet::new();
    for _ in 0..16 {
        let sfx = unique_test_suffix();
        assert!(seen.insert(sfx.clone()), "duplicate suffix {sfx}");
    }
}

#[test]
fn temp_artifact_guard_cleans_up_on_panic() {
    let path = std::env::temp_dir().join(format!("mind_mongo_guard_{}.tmp", unique_test_suffix()));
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
