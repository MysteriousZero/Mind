use super::*;

struct MinimalDummyBackend;

impl DatabaseBackend for MinimalDummyBackend {
    fn driver_id(&self) -> &'static str {
        "dummy"
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::default()
    }

    fn cancel_token(&self) -> Box<dyn CancelToken> {
        struct NoopCancel;
        impl CancelToken for NoopCancel {
            fn cancel(&self) {}
        }
        Box::new(NoopCancel)
    }

    fn execute_with_params(&self, _sql: &str, _params: &[CellValue]) -> DbResult<QueryResult> {
        Ok(QueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            affected_rows: Some(0),
        })
    }

    fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot> {
        Ok(SchemaSnapshot {
            schemas: Vec::new(),
            objects: Vec::new(),
            tables: Vec::new(),
            types: Vec::new(),
        })
    }

    fn fetch_table_rows(&self, _query: &TableQuery) -> DbResult<TablePage> {
        Err(DbError::UnsupportedOperation("not readable".into()))
    }
}

#[test]
fn connection_config_formats_sqlite_and_network_keys() {
    let sqlite = ConnectionConfig::sqlite("/tmp/sample.db");
    assert_eq!(sqlite.driver, "sqlite");
    assert_eq!(sqlite.connection_key(), "/tmp/sample.db");
    assert_eq!(sqlite.display_name(), "sample.db");

    let pg = ConnectionConfig::new("postgres")
        .with_param("host", "db.internal")
        .with_param("port", "5432")
        .with_param("database", "analytics");
    assert_eq!(pg.connection_key(), "postgres://db.internal:5432/analytics");
    assert_eq!(pg.display_name(), "analytics");
}

#[test]
fn optional_backend_operations_default_to_unsupported_error() {
    let mut backend = MinimalDummyBackend;
    assert!(matches!(
        backend.backup_to(Path::new("/tmp/out.db")),
        Err(DbError::UnsupportedOperation(_))
    ));
    assert!(matches!(
        backend.restore_from(Path::new("/tmp/in.db")),
        Err(DbError::UnsupportedOperation(_))
    ));
    assert!(matches!(
        backend.run_integrity_check(IntegrityCheckMode::Quick),
        Err(DbError::UnsupportedOperation(_))
    ));
}
