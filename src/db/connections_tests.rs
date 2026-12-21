use super::ConnectionStore;
use crate::db::backend::ConnectionConfig;
use std::path::Path;

#[test]
fn records_pins_and_removes_connections() {
    let store = ConnectionStore::open_in_memory().expect("open memory store");
    store
        .record_sqlite_opened(Path::new("/tmp/alpha.db"))
        .expect("record alpha");
    store
        .record_sqlite_opened(Path::new("/tmp/beta.db"))
        .expect("record beta");

    store.set_pinned("/tmp/alpha.db", true).expect("pin alpha");

    // Re-opening should preserve pin flag and promote alpha cleanly.
    store
        .record_sqlite_opened(Path::new("/tmp/alpha.db"))
        .expect("reopen alpha");

    let list = store.list_connections(10).expect("list connections");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].key, "/tmp/alpha.db");
    assert_eq!(list[0].name, "alpha.db");
    assert!(list[0].pinned);
    assert_eq!(list[1].key, "/tmp/beta.db");
    assert_eq!(list[1].name, "beta.db");
    assert!(!list[1].pinned);

    store
        .remove_connection("/tmp/beta.db")
        .expect("remove beta");
    let after = store.list_connections(10).expect("list after remove");
    assert_eq!(after.len(), 1);

    let pg = ConnectionConfig::new("postgres")
        .with_param("host", "localhost")
        .with_param("port", "5432")
        .with_param("database", "shop")
        .with_param("user", "postgres")
        .with_param("password", "super-secret");
    store.record_connection(&pg).expect("record postgres");

    let with_pg = store.list_connections(10).expect("list with pg");
    let pg_profile = with_pg
        .iter()
        .find(|p| p.driver == "postgres")
        .expect("pg profile");
    assert_eq!(pg_profile.name, "shop");
    assert!(!pg_profile.config_text.contains("super-secret"));
    let round_trip = pg_profile.to_connection_config();
    assert_eq!(round_trip.param("host"), Some("localhost"));
    assert_eq!(round_trip.param("database"), Some("shop"));
    assert_eq!(round_trip.param("password"), None);

    // Save profile with a custom alias and verify reconnecting preserves it.
    store
        .save_profile(Some(&pg_profile.key), Some("Prod Analytics"), &pg)
        .expect("rename profile");
    let reopened = store.record_connection(&pg).expect("reopen keeps alias");
    assert_eq!(reopened.name, "Prod Analytics");

    // Editing host/port migrates the key cleanly and preserves pin state.
    store.set_pinned(&reopened.key, true).expect("pin");
    let moved_pg = ConnectionConfig::new("postgres")
        .with_param("host", "db.internal")
        .with_param("port", "5433")
        .with_param("database", "shop")
        .with_param("user", "postgres");
    let updated = store
        .save_profile(Some(&reopened.key), Some("Prod Analytics"), &moved_pg)
        .expect("edit profile endpoint");
    assert_eq!(updated.key, "postgres://db.internal:5433/shop");
    assert_eq!(updated.name, "Prod Analytics");
    assert!(updated.pinned);
    assert!(
        store
            .get_connection(&reopened.key)
            .expect("old gone")
            .is_none()
    );
}

#[test]
fn saves_and_restores_sqlite_and_postgres_profiles_with_empty_and_edited_names() {
    let store = ConnectionStore::open_in_memory().expect("open memory store");

    // SQLite: custom profile name is trimmed and persisted, and re-opening with None keeps it.
    let sqlite_cfg = ConnectionConfig::sqlite(Path::new("/tmp/analytics.db"));
    let created = store
        .record_connection_with_name(&sqlite_cfg, Some("  Analytics Local  "))
        .expect("record sqlite with profile");
    assert_eq!(created.name, "Analytics Local");

    let restored = store
        .get_connection(&created.key)
        .expect("get sqlite")
        .expect("sqlite profile exists");
    assert_eq!(restored.name, "Analytics Local");

    let reopened = store
        .record_connection(&sqlite_cfg)
        .expect("reopen sqlite without explicit name");
    assert_eq!(reopened.name, "Analytics Local");

    // SQLite: editing profile name updates it cleanly.
    let edited = store
        .save_profile(Some(&created.key), Some("Analytics Prod"), &sqlite_cfg)
        .expect("edit sqlite profile");
    assert_eq!(edited.name, "Analytics Prod");

    // SQLite: empty/whitespace profile name falls back to filename.
    let empty_sqlite = ConnectionConfig::sqlite(Path::new("/tmp/empty.db"));
    let fallback_sqlite = store
        .record_connection_with_name(&empty_sqlite, Some("   "))
        .expect("record sqlite with whitespace profile");
    assert_eq!(fallback_sqlite.name, "empty.db");

    // PostgreSQL: empty profile falls back to database name; custom profile persists across restore.
    let pg_cfg = ConnectionConfig::new("postgres")
        .with_param("host", "pg.example.internal")
        .with_param("port", "5432")
        .with_param("database", "warehouse")
        .with_param("user", "analyst");
    let pg_fallback = store
        .record_connection_with_name(&pg_cfg, Some(""))
        .expect("record pg with empty profile");
    assert_eq!(pg_fallback.name, "warehouse");

    let pg_named = store
        .record_connection_with_name(&pg_cfg, Some("Primary Warehouse"))
        .expect("record pg with custom profile");
    assert_eq!(pg_named.name, "Primary Warehouse");

    let listed = store.list_connections(10).expect("list all");
    assert!(
        listed
            .iter()
            .any(|p| p.key == sqlite_cfg.connection_key() && p.name == "Analytics Prod")
    );
    assert!(
        listed
            .iter()
            .any(|p| p.key == pg_cfg.connection_key() && p.name == "Primary Warehouse")
    );
}
