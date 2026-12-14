use crate::db::error::DbResult;
use rusqlite::{Connection, OptionalExtension, params};
use std::fs;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedTabSnapshot {
    pub title: String,
    pub sql_text: String,
    pub saved_baseline: String,
    pub cursor_offset: i32,
    pub is_active: bool,
}

pub struct EditorSessionStore {
    connection: Connection,
}

impl EditorSessionStore {
    pub fn open_default() -> DbResult<Self> {
        let path = crate::db::history::default_store_path();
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
            CREATE TABLE IF NOT EXISTS editor_session_tabs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                connection_key TEXT NOT NULL,
                position INTEGER NOT NULL,
                title TEXT NOT NULL,
                sql_text TEXT NOT NULL,
                saved_baseline TEXT NOT NULL DEFAULT '',
                cursor_offset INTEGER NOT NULL DEFAULT 0,
                is_active INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
            );
            CREATE INDEX IF NOT EXISTS idx_editor_session_conn
                ON editor_session_tabs (connection_key, position, id);

            CREATE TABLE IF NOT EXISTS editor_session_meta (
                meta_key TEXT PRIMARY KEY,
                meta_value TEXT
            );
            ",
        )?;
        Ok(Self { connection })
    }

    pub fn save_tabs(&mut self, connection_key: &str, tabs: &[SavedTabSnapshot]) -> DbResult<()> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "DELETE FROM editor_session_tabs WHERE connection_key = ?1",
            [connection_key],
        )?;

        {
            let mut stmt = tx.prepare(
                "
                INSERT INTO editor_session_tabs (
                    connection_key, position, title, sql_text, saved_baseline, cursor_offset, is_active
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ",
            )?;

            for (pos, tab) in tabs.iter().enumerate() {
                stmt.execute(params![
                    connection_key,
                    pos as i64,
                    tab.title,
                    tab.sql_text,
                    tab.saved_baseline,
                    tab.cursor_offset,
                    i64::from(tab.is_active),
                ])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    pub fn load_tabs(&self, connection_key: &str) -> DbResult<Vec<SavedTabSnapshot>> {
        let mut stmt = self.connection.prepare(
            "
            SELECT title, sql_text, saved_baseline, cursor_offset, is_active
            FROM editor_session_tabs
            WHERE connection_key = ?1
            ORDER BY position ASC, id ASC
            ",
        )?;

        let rows = stmt.query_map([connection_key], |row| {
            Ok(SavedTabSnapshot {
                title: row.get(0)?,
                sql_text: row.get(1)?,
                saved_baseline: row.get(2)?,
                cursor_offset: row.get(3)?,
                is_active: row.get::<_, i64>(4)? != 0,
            })
        })?;

        let mut tabs = Vec::new();
        for row in rows {
            tabs.push(row?);
        }
        Ok(tabs)
    }

    pub fn set_last_connection_key(&self, key: Option<&str>) -> DbResult<()> {
        match key {
            Some(k) => {
                self.connection.execute(
                    "
                    INSERT INTO editor_session_meta (meta_key, meta_value)
                    VALUES ('last_connection_key', ?1)
                    ON CONFLICT(meta_key) DO UPDATE SET meta_value = excluded.meta_value
                    ",
                    [k],
                )?;
            }
            None => {
                self.connection.execute(
                    "DELETE FROM editor_session_meta WHERE meta_key = 'last_connection_key'",
                    [],
                )?;
            }
        }
        Ok(())
    }

    pub fn last_connection_key(&self) -> DbResult<Option<String>> {
        let value = self
            .connection
            .query_row(
                "SELECT meta_value FROM editor_session_meta WHERE meta_key = 'last_connection_key'",
                [],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_restores_and_isolates_tabs_per_connection() {
        let mut store = EditorSessionStore::open_in_memory().expect("open store");

        let tabs_a = vec![
            SavedTabSnapshot {
                title: "Query 1".into(),
                sql_text: "SELECT 1;".into(),
                saved_baseline: String::new(),
                cursor_offset: 9,
                is_active: false,
            },
            SavedTabSnapshot {
                title: "Top users".into(),
                sql_text: "SELECT * FROM users;".into(),
                saved_baseline: "SELECT * FROM users;".into(),
                cursor_offset: 4,
                is_active: true,
            },
        ];

        store.save_tabs("/tmp/a.db", &tabs_a).expect("save tabs a");
        store
            .save_tabs(
                "/tmp/b.db",
                &[SavedTabSnapshot {
                    title: "Other".into(),
                    sql_text: "SELECT 2;".into(),
                    saved_baseline: String::new(),
                    cursor_offset: 0,
                    is_active: true,
                }],
            )
            .expect("save tabs b");

        let loaded_a = store.load_tabs("/tmp/a.db").expect("load tabs a");
        assert_eq!(loaded_a, tabs_a);

        // Saving empty list clears that connection's tabs without affecting others.
        store.save_tabs("/tmp/a.db", &[]).expect("clear tabs a");
        assert!(
            store
                .load_tabs("/tmp/a.db")
                .expect("load a empty")
                .is_empty()
        );
        assert_eq!(store.load_tabs("/tmp/b.db").expect("load b").len(), 1);
    }

    #[test]
    fn tracks_last_connection_key_for_startup_recovery() {
        let store = EditorSessionStore::open_in_memory().expect("open store");
        assert_eq!(store.last_connection_key().expect("read"), None);

        store
            .set_last_connection_key(Some("/tmp/work.db"))
            .expect("set");
        assert_eq!(
            store.last_connection_key().expect("read"),
            Some("/tmp/work.db".to_string())
        );

        store.set_last_connection_key(None).expect("clear");
        assert_eq!(store.last_connection_key().expect("read"), None);
    }
}
