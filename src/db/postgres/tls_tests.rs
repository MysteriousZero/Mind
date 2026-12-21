use super::*;
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn parses_all_ssl_modes_and_rejects_unknown_mode() {
    assert_eq!(
        PgSslMode::from_param("disable").unwrap(),
        PgSslMode::Disable
    );
    assert_eq!(PgSslMode::from_param("PREFER").unwrap(), PgSslMode::Prefer);
    assert_eq!(
        PgSslMode::from_param("require").unwrap(),
        PgSslMode::Require
    );
    assert_eq!(
        PgSslMode::from_param("verify-ca").unwrap(),
        PgSslMode::VerifyCa
    );
    assert_eq!(
        PgSslMode::from_param("verify-full").unwrap(),
        PgSslMode::VerifyFull
    );
    assert!(PgSslMode::from_param("invalid-mode").is_err());
}

#[test]
fn builds_tls_config_for_disable_require_and_validates_ca_file() {
    let disable_cfg = ConnectionConfig::new("postgres")
        .with_param("user", "postgres")
        .with_param("sslmode", "disable");
    let disabled = PostgresTlsConfig::from_connection_config(&disable_cfg).unwrap();
    assert_eq!(disabled.mode, PgSslMode::Disable);
    assert!(disabled.make_connector().is_none());

    let require_cfg = ConnectionConfig::new("postgres")
        .with_param("user", "postgres")
        .with_param("sslmode", "require");
    let required = PostgresTlsConfig::from_connection_config(&require_cfg).unwrap();
    assert_eq!(required.mode, PgSslMode::Require);
    assert!(required.make_connector().is_some());

    let missing_ca = ConnectionConfig::new("postgres")
        .with_param("user", "postgres")
        .with_param("sslmode", "verify-ca")
        .with_param("sslrootcert", "/nonexistent/mind-test-ca.pem");
    assert!(PostgresTlsConfig::from_connection_config(&missing_ca).is_err());

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let empty_pem = std::env::temp_dir().join(format!("mind_empty_ca_{nonce}.pem"));
    {
        let mut file = File::create(&empty_pem).unwrap();
        writeln!(file, "not a certificate").unwrap();
    }
    let invalid_ca = ConnectionConfig::new("postgres")
        .with_param("user", "postgres")
        .with_param("sslmode", "verify-full")
        .with_param("sslrootcert", empty_pem.to_string_lossy().into_owned());
    let err = PostgresTlsConfig::from_connection_config(&invalid_ca);
    let _ = std::fs::remove_file(&empty_pem);
    assert!(err.is_err());
}
