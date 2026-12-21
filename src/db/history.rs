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

pub(crate) fn resolve_store_path_with<'a>(get_var: impl Fn(&str) -> Option<&'a str>) -> PathBuf {
    let non_empty = |name: &str| get_var(name).map(str::trim).filter(|s| !s.is_empty());

    let data_dir = non_empty("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| non_empty("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| non_empty("APPDATA").map(PathBuf::from))
        .or_else(|| non_empty("HOME").map(|home| PathBuf::from(home).join(".local").join("share")))
        .or_else(|| {
            non_empty("USERPROFILE").map(|home| PathBuf::from(home).join("AppData").join("Local"))
        })
        .unwrap_or_else(|| PathBuf::from("."));

    data_dir.join("mind").join("mind.db")
}

pub(crate) fn default_store_path() -> PathBuf {
    let xdg = std::env::var("XDG_DATA_HOME").ok();
    let local_app_data = std::env::var("LOCALAPPDATA").ok();
    let app_data = std::env::var("APPDATA").ok();
    let home = std::env::var("HOME").ok();
    let user_profile = std::env::var("USERPROFILE").ok();

    resolve_store_path_with(|name| match name {
        "XDG_DATA_HOME" => xdg.as_deref(),
        "LOCALAPPDATA" => local_app_data.as_deref(),
        "APPDATA" => app_data.as_deref(),
        "HOME" => home.as_deref(),
        "USERPROFILE" => user_profile.as_deref(),
        _ => None,
    })
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
