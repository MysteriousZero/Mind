use super::helpers::{
    TempArtifactGuard, parse_postgres_url, unique_test_suffix, validate_external_pg_database,
};
use std::collections::HashSet;

#[test]
fn rejects_dangerous_external_postgres_databases() {
    assert!(validate_external_pg_database("mind_test_db", false).is_err());
    for bad in [
        "",
        "postgres",
        "template0",
        "template1",
        "rdsadmin",
        "production",
        "shop",
    ] {
        assert!(validate_external_pg_database(bad, true).is_err());
    }
    assert!(validate_external_pg_database("mind_test_db", true).is_ok());
    assert!(parse_postgres_url("postgres://u:p@localhost:5432/mind_test_db", false).is_err());
    assert!(parse_postgres_url("postgres://u:p@localhost:5432/postgres", true).is_err());
    assert!(parse_postgres_url("postgres://u:p@localhost:5432/production", true).is_err());
    assert!(parse_postgres_url("postgres://u:p@localhost:5432/mind_test_db", true).is_ok());
}

#[test]
fn parses_percent_encoded_credentials_and_query_params() {
    let cfg = parse_postgres_url(
        "postgresql://user%40org:p%40ss%3A1%2F2@db.example.com:5433/mind_test_db?sslmode=require&sslrootcert=%2Ftmp%2Fca.pem",
        true,
    )
    .expect("valid postgres url");
    assert_eq!(cfg.params.get("user").map(String::as_str), Some("user@org"));
    assert_eq!(
        cfg.params.get("password").map(String::as_str),
        Some("p@ss:1/2")
    );
    assert_eq!(
        cfg.params.get("host").map(String::as_str),
        Some("db.example.com")
    );
    assert_eq!(cfg.params.get("port").map(String::as_str), Some("5433"));
    assert_eq!(
        cfg.params.get("database").map(String::as_str),
        Some("mind_test_db")
    );
    assert_eq!(
        cfg.params.get("sslmode").map(String::as_str),
        Some("require")
    );
    assert_eq!(
        cfg.params.get("sslrootcert").map(String::as_str),
        Some("/tmp/ca.pem")
    );

    assert!(parse_postgres_url("postgres://u:p%ZZ@localhost:5432/mind_test_db", true).is_err());
}

#[test]
fn unique_suffixes_are_distinct_and_within_identifier_limits() {
    let mut seen = HashSet::new();
    for _ in 0..16 {
        let sfx = unique_test_suffix();
        assert!(seen.insert(sfx.clone()), "duplicate suffix {sfx}");
        assert!(format!("idx_mind_it_{sfx}_orders_cust").len() <= 63);
    }
}

#[test]
fn temp_artifact_guard_cleans_up_on_panic() {
    let path = std::env::temp_dir().join(format!("mind_pg_guard_{}.tmp", unique_test_suffix()));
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
