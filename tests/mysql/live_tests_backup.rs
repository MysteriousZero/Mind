use super::helpers::start_mysql_test_target;
use crate::common::test_helpers::{
    SqlCleanupGuard, TempArtifactGuard, env_flag_enabled, has_tool, unique_test_suffix,
};
use mind::db::registry::DriverRegistry;

#[test]
fn live_mysql_backup_restore_suite() {
    let Some(target) = start_mysql_test_target() else {
        return;
    };
    let require_tools = env_flag_enabled("MIND_TEST_REQUIRE_BACKUP_TOOLS");
    if !has_tool("mysqldump") || !has_tool("mysql") {
        if require_tools {
            panic!("mysqldump and mysql are required when MIND_TEST_REQUIRE_BACKUP_TOOLS=1");
        }
        eprintln!("SKIPPED live_mysql_backup_restore_suite: mysqldump/mysql not in PATH");
        return;
    }

    let cfg = target.config();
    let registry = DriverRegistry::with_builtin_drivers();
    let mut backend = registry.connect(cfg).expect("connect live mysql");
    let tbl = format!("mind_it_bk_{}", unique_test_suffix());
    let _table_guard = SqlCleanupGuard {
        config: cfg.clone(),
        stmts: vec![format!("DROP TABLE IF EXISTS `{tbl}`")],
    };
    backend
        .execute_with_params(
            &format!("CREATE TABLE `{tbl}` (id INT PRIMARY KEY, label VARCHAR(64) NOT NULL)"),
            &[],
        )
        .expect("create backup test table");
    backend
        .execute_with_params(
            &format!("INSERT INTO `{tbl}` (id, label) VALUES (1, 'one'), (2, 'two')"),
            &[],
        )
        .expect("seed backup test table");

    let backup_path =
        std::env::temp_dir().join(format!("mind_mysql_live_{}.sql", unique_test_suffix()));
    let _backup_guard = TempArtifactGuard(backup_path.clone());
    let report = backend.backup_to(&backup_path).expect("mysqldump backup");
    assert!(report.bytes > 0);
    backend
        .execute_with_params(&format!("DROP TABLE `{tbl}`"), &[])
        .expect("drop before restore");
    let restore = backend.restore_from(&backup_path).expect("mysql restore");

    let schema = restore.schema.expect("schema snapshot after restore");
    assert!(
        schema
            .tables
            .iter()
            .any(|t| mind::db::schema::SchemaSnapshot::split_qualified_name(&t.name).1 == tbl),
        "restored schema missing {tbl}"
    );
    let restored = backend
        .execute_with_params(&format!("SELECT id, label FROM `{tbl}` ORDER BY id"), &[])
        .expect("query restored rows");
    assert_eq!(restored.rows.len(), 2);
    assert_eq!(restored.rows[0][1].display_text(), "one");
    assert_eq!(restored.rows[1][1].display_text(), "two");
}
