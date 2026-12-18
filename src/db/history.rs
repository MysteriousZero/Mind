use crate::db::error::DbResult;
use rusqlite::{Connection, params};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub tab_title: String,
    pub sql: String,
    pub status: String,
    pub summary: String,
    pub duration_ms: i64,
    pub executed_at: String,
}

#[derive(Debug, Clone)]
pub struct SavedQuery {
    pub id: i64,
    pub name: String,
    pub sql: String,
    pub created_at: String,
}

pub struct HistoryStore {
    connection: Connection,
}

impl HistoryStore {
    pub fn open_default() -> DbResult<Self> {
        let path = default_store_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        Self::open_path(&path)
    }

    pub fn open_path(path: impl AsRef<Path>) -> DbResult<Self> {
        let connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(2))?;
        Self::init(connection)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> DbResult<Self> {
        let connection = Connection::open_in_memory()?;
        Self::init(connection)
    }

    fn init(connection: Connection) -> DbResult<Self> {
        connection.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS query_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                connection_key TEXT NOT NULL,
                tab_title TEXT NOT NULL,
                sql TEXT NOT NULL,
                status TEXT NOT NULL,
                summary TEXT NOT NULL,
                duration_ms INTEGER NOT NULL,
                executed_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
            );
            CREATE INDEX IF NOT EXISTS idx_query_history_conn_id
                ON query_history (connection_key, id DESC);

            CREATE TABLE IF NOT EXISTS saved_queries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                connection_key TEXT NOT NULL,
                name TEXT NOT NULL,
                sql TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
            );
            CREATE INDEX IF NOT EXISTS idx_saved_queries_conn_id
                ON saved_queries (connection_key, id DESC);
            ",
        )?;

        Ok(Self { connection })
    }

    pub fn record_history(
        &self,
        connection_key: &str,
        tab_title: &str,
        sql: &str,
        status: &str,
        summary: &str,
        duration_ms: u64,
    ) -> DbResult<()> {
        self.connection.execute(
            "
            INSERT INTO query_history (connection_key, tab_title, sql, status, summary, duration_ms)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ",
            params![
                connection_key,
                tab_title,
                sql,
                status,
                summary,
                duration_ms as i64
            ],
        )?;
        Ok(())
    }

    pub fn list_history(
        &self,
        connection_key: Option<&str>,
        limit: usize,
    ) -> DbResult<Vec<HistoryEntry>> {
        let entries = match connection_key {
            Some(key) => {
                let mut stmt = self.connection.prepare(
                    "
                    SELECT tab_title, sql, status, summary, duration_ms, executed_at
                    FROM query_history
                    WHERE connection_key = ?1
                    ORDER BY id DESC
                    LIMIT ?2
                    ",
                )?;
                stmt.query_map(params![key, limit as i64], map_history_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            }
            None => {
                let mut stmt = self.connection.prepare(
                    "
                    SELECT tab_title, sql, status, summary, duration_ms, executed_at
                    FROM query_history
                    ORDER BY id DESC
                    LIMIT ?1
                    ",
                )?;
                stmt.query_map(params![limit as i64], map_history_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            }
        };

        Ok(entries)
    }

    pub fn clear_history(&self, connection_key: Option<&str>) -> DbResult<()> {
        match connection_key {
            Some(key) => {
                self.connection.execute(
                    "DELETE FROM query_history WHERE connection_key = ?1",
                    params![key],
                )?;
            }
            None => {
                self.connection.execute("DELETE FROM query_history", [])?;
            }
        }
        Ok(())
    }

    pub fn save_query(&self, connection_key: &str, name: &str, sql: &str) -> DbResult<SavedQuery> {
        self.connection.execute(
            "
            INSERT INTO saved_queries (connection_key, name, sql)
            VALUES (?1, ?2, ?3)
            ",
            params![connection_key, name, sql],
        )?;

        let id = self.connection.last_insert_rowid();
        let query = self.connection.query_row(
            "
            SELECT id, name, sql, created_at
            FROM saved_queries
            WHERE id = ?1
            ",
            params![id],
            map_saved_row,
        )?;

        Ok(query)
    }

    pub fn list_saved_queries(&self, connection_key: Option<&str>) -> DbResult<Vec<SavedQuery>> {
        let queries = match connection_key {
            Some(key) => {
                let mut stmt = self.connection.prepare(
                    "
                    SELECT id, name, sql, created_at
                    FROM saved_queries
                    WHERE connection_key = ?1
                    ORDER BY id DESC
                    ",
                )?;
                stmt.query_map(params![key], map_saved_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            }
            None => {
                let mut stmt = self.connection.prepare(
                    "
                    SELECT id, name, sql, created_at
                    FROM saved_queries
                    ORDER BY id DESC
                    ",
                )?;
                stmt.query_map([], map_saved_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            }
        };

        Ok(queries)
    }

    pub fn delete_saved_query(&self, id: i64, connection_key: &str) -> DbResult<()> {
        self.connection.execute(
            "DELETE FROM saved_queries WHERE id = ?1 AND connection_key = ?2",
            params![id, connection_key],
        )?;
        Ok(())
    }
}

fn map_history_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry {
        tab_title: row.get(0)?,
        sql: row.get(1)?,
        status: row.get(2)?,
        summary: row.get(3)?,
        duration_ms: row.get(4)?,
        executed_at: row.get(5)?,
    })
}

fn map_saved_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavedQuery> {
    Ok(SavedQuery {
        id: row.get(0)?,
        name: row.get(1)?,
        sql: row.get(2)?,
        created_at: row.get(3)?,
    })
}

pub(crate) fn default_store_path() -> PathBuf {
    let data_dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from("."));

    data_dir.join("mind").join("mind.db")
}

#[cfg(test)]
mod tests {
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
}
