use crate::db::backend::ConnectionConfig;
use crate::db::error::DbResult;
use rusqlite::{Connection, OptionalExtension, params};
use std::fs;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionProfile {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub path: String,
    pub driver: String,
    pub config_text: String,
    pub pinned: bool,
    pub last_opened_at: String,
}

impl ConnectionProfile {
    pub fn to_connection_config(&self) -> ConnectionConfig {
        if self.driver == "sqlite" && self.config_text.trim().is_empty() {
            return ConnectionConfig::sqlite(&self.path);
        }
        let mut config = ConnectionConfig::new(self.driver.as_str());
        for line in self.config_text.lines() {
            if let Some((k, v)) = line.split_once('=')
                && !k.trim().is_empty()
            {
                config.params.insert(k.trim().to_string(), v.to_string());
            }
        }
        if self.driver == "sqlite" && config.param("path").is_none() {
            config.params.insert("path".to_string(), self.path.clone());
        }
        config
    }
}

fn serialize_non_secret_config(config: &ConnectionConfig) -> String {
    config
        .params
        .iter()
        .filter(|(k, _)| k.as_str() != "password")
        .map(|(k, v)| {
            if k.as_str() == "uri" {
                format!("{k}={}", crate::db::backend::sanitize_uri_credentials(v))
            } else {
                format!("{k}={v}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub struct ConnectionStore {
    connection: Connection,
}

impl ConnectionStore {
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
            CREATE TABLE IF NOT EXISTS saved_connections (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                key TEXT NOT NULL UNIQUE,
                name TEXT NOT NULL,
                path TEXT NOT NULL,
                driver TEXT NOT NULL DEFAULT 'sqlite',
                config_text TEXT NOT NULL DEFAULT '',
                pinned INTEGER NOT NULL DEFAULT 0,
                last_opened_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
            );
            CREATE INDEX IF NOT EXISTS idx_saved_connections_order
                ON saved_connections (pinned DESC, last_opened_at DESC, id DESC);
            ",
        )?;

        let has_config_text: bool = connection
            .prepare("PRAGMA table_info('saved_connections')")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(Result::ok)
            .any(|col| col == "config_text");
        if !has_config_text {
            connection.execute(
                "ALTER TABLE saved_connections ADD COLUMN config_text TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }

        Ok(Self { connection })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn record_sqlite_opened(&self, path: &Path) -> DbResult<()> {
        self.record_connection(&ConnectionConfig::sqlite(path))?;
        Ok(())
    }

    pub fn record_connection(&self, config: &ConnectionConfig) -> DbResult<ConnectionProfile> {
        self.record_connection_with_name(config, None)
    }

    pub fn record_connection_with_name(
        &self,
        config: &ConnectionConfig,
        custom_name: Option<&str>,
    ) -> DbResult<ConnectionProfile> {
        let key = config.connection_key();
        let explicit_name = custom_name.map(str::trim).filter(|s| !s.is_empty());
        let insert_name = explicit_name
            .map(str::to_string)
            .unwrap_or_else(|| config.display_name());
        let config_text = serialize_non_secret_config(config);

        self.connection.execute(
            "
            INSERT INTO saved_connections (key, name, path, driver, config_text, last_opened_at)
            VALUES (?1, ?2, ?3, ?4, ?5, datetime('now', 'localtime'))
            ON CONFLICT(key) DO UPDATE SET
                name = COALESCE(?6, saved_connections.name),
                path = excluded.path,
                driver = excluded.driver,
                config_text = excluded.config_text,
                last_opened_at = datetime('now', 'localtime')
            ",
            params![
                key,
                insert_name,
                key,
                config.driver,
                config_text,
                explicit_name
            ],
        )?;

        self.get_connection(&key)?.ok_or_else(|| {
            crate::db::error::DbError::InvalidOperation("Failed to load saved connection.".into())
        })
    }

    pub fn save_profile(
        &self,
        original_key: Option<&str>,
        custom_name: Option<&str>,
        config: &ConnectionConfig,
    ) -> DbResult<ConnectionProfile> {
        let new_key = config.connection_key();
        let resolved_name = custom_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| config.display_name());
        let config_text = serialize_non_secret_config(config);

        let tx = self.connection.unchecked_transaction()?;
        let mut preserved_pin = false;

        if let Some(old_key) = original_key
            && old_key != new_key
        {
            preserved_pin = tx
                .query_row(
                    "SELECT pinned FROM saved_connections WHERE key = ?1",
                    [old_key],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .unwrap_or(0)
                != 0;
            tx.execute("DELETE FROM saved_connections WHERE key = ?1", [old_key])?;
        }

        tx.execute(
            "
            INSERT INTO saved_connections (key, name, path, driver, config_text, pinned, last_opened_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now', 'localtime'))
            ON CONFLICT(key) DO UPDATE SET
                name = excluded.name,
                path = excluded.path,
                driver = excluded.driver,
                config_text = excluded.config_text,
                pinned = MAX(saved_connections.pinned, excluded.pinned)
            ",
            params![
                new_key,
                resolved_name,
                new_key,
                config.driver,
                config_text,
                i64::from(preserved_pin)
            ],
        )?;
        tx.commit()?;

        self.get_connection(&new_key)?.ok_or_else(|| {
            crate::db::error::DbError::InvalidOperation("Failed to save connection profile.".into())
        })
    }

    pub fn get_connection(&self, key: &str) -> DbResult<Option<ConnectionProfile>> {
        self.connection
            .query_row(
                "
                SELECT id, key, name, path, driver, config_text, pinned, last_opened_at
                FROM saved_connections
                WHERE key = ?1
                ",
                [key],
                map_profile_row,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_connections(&self, limit: usize) -> DbResult<Vec<ConnectionProfile>> {
        let mut stmt = self.connection.prepare(
            "
            SELECT id, key, name, path, driver, config_text, pinned, last_opened_at
            FROM saved_connections
            ORDER BY pinned DESC, last_opened_at DESC, id DESC
            LIMIT ?1
            ",
        )?;

        let rows = stmt
            .query_map(params![limit as i64], map_profile_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(rows)
    }

    pub fn set_pinned(&self, key: &str, pinned: bool) -> DbResult<()> {
        self.connection.execute(
            "UPDATE saved_connections SET pinned = ?1 WHERE key = ?2",
            params![i64::from(pinned), key],
        )?;
        Ok(())
    }

    pub fn remove_connection(&self, key: &str) -> DbResult<()> {
        self.connection
            .execute("DELETE FROM saved_connections WHERE key = ?1", params![key])?;
        Ok(())
    }
}

fn map_profile_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConnectionProfile> {
    let pinned_int: i64 = row.get(6)?;
    Ok(ConnectionProfile {
        id: row.get(0)?,
        key: row.get(1)?,
        name: row.get(2)?,
        path: row.get(3)?,
        driver: row.get(4)?,
        config_text: row.get(5)?,
        pinned: pinned_int != 0,
        last_opened_at: row.get(7)?,
    })
}

#[cfg(test)]
mod tests {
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
}
