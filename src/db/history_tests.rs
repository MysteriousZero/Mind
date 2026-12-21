use super::HistoryStore;

#[test]
fn records_lists_and_clears_per_connection_history() {
    let store = HistoryStore::open_in_memory().expect("open memory store");
    store
        .record_history("/tmp/a.db", "Query 1", "SELECT 1;", "ok", "1 row(s)", 4)
        .expect("record a");
    store
        .record_history(
            "/tmp/b.db",
            "Query 2",
            "SELECT 2;",
            "error",
            "syntax error",
            1,
        )
        .expect("record b");

    let a_entries = store.list_history(Some("/tmp/a.db"), 50).expect("list a");
    assert_eq!(a_entries.len(), 1);
    assert_eq!(a_entries[0].tab_title, "Query 1");
    assert_eq!(a_entries[0].sql, "SELECT 1;");

    let all = store.list_history(None, 50).expect("list all");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].sql, "SELECT 2;");

    store.clear_history(Some("/tmp/a.db")).expect("clear a");
    assert!(
        store
            .list_history(Some("/tmp/a.db"), 50)
            .expect("list a after clear")
            .is_empty()
    );
    assert_eq!(
        store
            .list_history(Some("/tmp/b.db"), 50)
            .expect("list b intact")
            .len(),
        1
    );
}

#[test]
fn saves_lists_and_deletes_saved_queries() {
    let store = HistoryStore::open_in_memory().expect("open memory store");
    let saved = store
        .save_query(
            "/tmp/a.db",
            "Active users",
            "SELECT * FROM users WHERE active = 1;",
        )
        .expect("save query");

    let list = store
        .list_saved_queries(Some("/tmp/a.db"))
        .expect("list saved");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Active users");

    store
        .delete_saved_query(saved.id, "/tmp/other.db")
        .expect("scoped delete should ignore other connection");
    assert_eq!(
        store
            .list_saved_queries(Some("/tmp/a.db"))
            .expect("list still present")
            .len(),
        1
    );

    store
        .delete_saved_query(saved.id, "/tmp/a.db")
        .expect("delete saved query");
    assert!(
        store
            .list_saved_queries(Some("/tmp/a.db"))
            .expect("list empty")
            .is_empty()
    );
}
