use super::helpers::{
    SqlCleanupGuard, TempArtifactGuard, has_tool, start_postgres_test_target, unique_test_suffix,
};
use crate::db::registry::DriverRegistry;

#[test]
fn live_postgres_backup_restore_suite() {
    let Some(target) = start_postgres_test_target() else {
        return;
    };
    let require_tools = std::env::var("MIND_TEST_REQUIRE_BACKUP_TOOLS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !has_tool("pg_dump") || !has_tool("pg_restore") {
        if require_tools {
            panic!("pg_dump and pg_restore are required when MIND_TEST_REQUIRE_BACKUP_TOOLS=1");
        }
        eprintln!("SKIPPED live_postgres_backup_restore_suite: pg_dump/pg_restore not in PATH");
        return;
    }

    let cfg = target.config();
    let registry = DriverRegistry::with_builtin_drivers();
    let mut backend = registry.connect(cfg).expect("connect live postgres");
    let tbl = format!("mind_it_bk_{}", unique_test_suffix());
    let _table_guard = SqlCleanupGuard {
        config: cfg.clone(),
        stmts: vec![format!("DROP TABLE IF EXISTS {tbl}")],
    };
    backend
        .execute_with_params(
            &format!("CREATE TABLE {tbl} (id INTEGER PRIMARY KEY, note TEXT NOT NULL)"),
            &[],
        )
        .expect("create backup test table");
    backend
        .execute_with_params(
            &format!("INSERT INTO {tbl} (id, note) VALUES (1, 'alpha'), (2, 'beta')"),
            &[],
        )
        .expect("seed backup test table");

    let dump_path =
        std::env::temp_dir().join(format!("mind_pg_live_{}.dump", unique_test_suffix()));
    let _dump_guard = TempArtifactGuard(dump_path.clone());
    let backup = backend.backup_to(&dump_path).expect("pg_dump backup");
    assert!(backup.bytes > 0);

    backend
        .execute_with_params(&format!("DROP TABLE {tbl}"), &[])
        .expect("drop before restore");
    let restore = backend.restore_from(&dump_path).expect("pg_restore");

    let schema = restore.schema.expect("schema snapshot after restore");
    assert!(
        schema.tables.iter().any(|t| t.name == tbl),
        "restored schema missing {tbl}"
    );
    let rows = backend
        .execute_with_params(&format!("SELECT id, note FROM {tbl} ORDER BY id"), &[])
        .expect("query restored rows");
    assert_eq!(rows.rows.len(), 2);
    assert_eq!(rows.rows[0][1].display_text(), "alpha");
    assert_eq!(rows.rows[1][1].display_text(), "beta");
}
