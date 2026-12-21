mod common;

use common::test_helpers::{TempArtifactGuard, unique_test_suffix};
use std::collections::HashSet;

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
    let path = std::env::temp_dir().join(format!("mind_guard_{}.tmp", unique_test_suffix()));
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
