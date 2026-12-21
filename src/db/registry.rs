use crate::db::backend::{ConnectionConfig, DatabaseBackend};
use crate::db::error::{DbError, DbResult};
use crate::db::mongodb::MongoBackend;
use crate::db::mysql::MySqlBackend;
use crate::db::postgres::PostgresBackend;
use crate::db::sqlite::SqliteBackend;
use std::collections::HashMap;

pub type BackendFactory = fn(&ConnectionConfig) -> DbResult<Box<dyn DatabaseBackend>>;

#[derive(Clone, Copy)]
struct RegisteredDriver {
    display_name: &'static str,
    factory: BackendFactory,
}

/// Resolves database driver identifiers to backend implementations and constructs connections.
pub struct DriverRegistry {
    drivers: HashMap<&'static str, RegisteredDriver>,
}

impl DriverRegistry {
    pub fn new() -> Self {
        Self {
            drivers: HashMap::new(),
        }
    }

    pub fn with_builtin_drivers() -> Self {
        let mut registry = Self::new();
        registry.register("sqlite", "SQLite", SqliteBackend::connect);
        registry.register("postgres", "PostgreSQL", PostgresBackend::connect);
        registry.register("mysql", "MySQL", MySqlBackend::connect);
        registry.register("mongodb", "MongoDB", MongoBackend::connect);
        registry
    }

    pub fn register(
        &mut self,
        driver_id: &'static str,
        display_name: &'static str,
        factory: BackendFactory,
    ) {
        self.drivers.insert(
            driver_id,
            RegisteredDriver {
                display_name,
                factory,
            },
        );
    }

    pub fn connect(&self, config: &ConnectionConfig) -> DbResult<Box<dyn DatabaseBackend>> {
        let entry = self.drivers.get(config.driver.as_str()).ok_or_else(|| {
            DbError::UnsupportedOperation(format!(
                "Unsupported database driver '{}'.",
                config.driver
            ))
        })?;
        (entry.factory)(config)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn supported_drivers(&self) -> Vec<(&'static str, &'static str)> {
        let mut list: Vec<(&'static str, &'static str)> = self
            .drivers
            .iter()
            .map(|(&id, entry)| (id, entry.display_name))
            .collect();
        list.sort_by_key(|(id, _)| *id);
        list
    }
}

impl Default for DriverRegistry {
    fn default() -> Self {
        Self::with_builtin_drivers()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_connects_sqlite_and_rejects_unknown_driver() {
        let registry = DriverRegistry::with_builtin_drivers();
        assert_eq!(
            registry.supported_drivers(),
            vec![
                ("mongodb", "MongoDB"),
                ("mysql", "MySQL"),
                ("postgres", "PostgreSQL"),
                ("sqlite", "SQLite")
            ]
        );

        let backend = registry
            .connect(&ConnectionConfig::sqlite(":memory:"))
            .expect("sqlite connection should succeed");
        assert_eq!(backend.driver_id(), "sqlite");

        let unknown = ConnectionConfig::new("oracle");
        let err = match registry.connect(&unknown) {
            Ok(_) => panic!("unknown driver must fail"),
            Err(err) => err,
        };
        assert!(matches!(err, DbError::UnsupportedOperation(_)));
    }
}
