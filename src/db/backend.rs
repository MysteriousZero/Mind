#[path = "backend_types.rs"]
mod types;
pub use types::*;

use crate::db::error::{DbError, DbResult};
use crate::db::query::{
    CellValue, ExplainPlanRow, QueryResult, RowLocator, SqlStatementIssue, TablePage, TableQuery,
};
use crate::db::schema::SchemaSnapshot;
use std::collections::BTreeMap;
use std::path::Path;

/// Driver- and UI-agnostic handle for cancelling an in-flight query or operation.
pub trait CancelToken: Send + Sync {
    fn cancel(&self);
}

/// Driver-agnostic connection configuration built around a driver identifier and settings map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionConfig {
    pub driver: String,
    pub params: BTreeMap<String, String>,
}

impl ConnectionConfig {
    pub fn new(driver: impl Into<String>) -> Self {
        Self {
            driver: driver.into(),
            params: BTreeMap::new(),
        }
    }

    pub fn with_param(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.params.insert(key.into(), value.into());
        self
    }

    pub fn param(&self, key: &str) -> Option<&str> {
        self.params.get(key).map(String::as_str)
    }

    pub fn sqlite(path: impl AsRef<Path>) -> Self {
        Self::new("sqlite").with_param("path", path.as_ref().to_string_lossy().into_owned())
    }

    pub fn connection_key(&self) -> String {
        if let Some(path) = self.param("path") {
            return path.to_string();
        }
        if let Some(uri) = self.param("uri").map(str::trim).filter(|s| !s.is_empty()) {
            let mut key = sanitize_uri_credentials(uri);
            if let Some(db) = self
                .param("database")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                key.push_str(&format!("|db={db}"));
            }
            if let Some(user) = self.param("user").map(str::trim).filter(|s| !s.is_empty()) {
                key.push_str(&format!("|user={user}"));
            }
            return key;
        }
        let host = self.param("host").unwrap_or("localhost");
        let port = self.param("port").unwrap_or("");
        let database = self.param("database").unwrap_or("");
        let user = self.param("user").map(str::trim).unwrap_or("");
        let authority = if port.is_empty() {
            host.to_string()
        } else {
            format!("{host}:{port}")
        };
        if self.driver == "mongodb" && !user.is_empty() {
            format!("{}://{user}@{authority}/{database}", self.driver)
        } else {
            format!("{}://{authority}/{database}", self.driver)
        }
    }

    pub fn display_name(&self) -> String {
        if let Some(path) = self.param("path")
            && let Some(name) = Path::new(path).file_name().and_then(|n| n.to_str())
            && !name.is_empty()
        {
            return name.to_string();
        }
        if let Some(db) = self.param("database").filter(|s| !s.is_empty()) {
            return db.to_string();
        }
        self.connection_key()
    }
}

/// Strips any embedded password from a `scheme://user:password@host...` URI.
pub fn sanitize_uri_credentials(uri: &str) -> String {
    let Some((scheme, rest)) = uri.split_once("://") else {
        return uri.to_string();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let tail = &rest[authority_end..];
    let Some((userinfo, host_part)) = authority.rsplit_once('@') else {
        // Fail closed if a malformed credential-bearing URI contains `@` after an unencoded `/`, `?`, or `#`.
        if let Some(last_at) = rest.rfind('@') {
            return format!("{scheme}://redacted@{}", &rest[last_at + 1..]);
        }
        return uri.to_string();
    };
    if let Some((user, _pass)) = userinfo.split_once(':') {
        if user.is_empty() {
            format!("{scheme}://{host_part}{tail}")
        } else {
            format!("{scheme}://{user}@{host_part}{tail}")
        }
    } else {
        uri.to_string()
    }
}

/// Describes operations supported by a backend implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackendCapabilities {
    pub transactions: bool,
    pub explain_plan: bool,
    pub integrity_check: bool,
    pub foreign_key_check: bool,
    pub backup_restore: bool,
    pub csv_import: bool,
    pub query_cancellation: bool,
    pub maintenance: bool,
    pub materialized_views: bool,
    pub relation_sizes: bool,
    pub activity_monitoring: bool,
}

fn unsupported(driver: &str, feature: &str) -> DbError {
    DbError::UnsupportedOperation(format!("Backend '{driver}' does not support {feature}."))
}

/// Object-safe backend contract executed on the database session worker thread.
pub trait DatabaseBackend: Send {
    fn driver_id(&self) -> &'static str;

    fn capabilities(&self) -> BackendCapabilities;

    fn cancel_token(&self) -> Box<dyn CancelToken>;

    fn execute_with_params(&self, sql: &str, params: &[CellValue]) -> DbResult<QueryResult>;

    fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot>;

    fn fetch_table_rows(&self, query: &TableQuery) -> DbResult<TablePage>;

    fn validate_statements(&self, _statements: &[(usize, String)]) -> Vec<SqlStatementIssue> {
        Vec::new()
    }

    fn explain_query_plan_with_params(
        &self,
        _sql: &str,
        _params: &[CellValue],
    ) -> DbResult<Vec<ExplainPlanRow>> {
        Err(unsupported(self.driver_id(), "EXPLAIN QUERY PLAN"))
    }

    fn in_transaction(&self) -> bool {
        false
    }

    fn begin_transaction(&self) -> DbResult<()> {
        Err(unsupported(self.driver_id(), "transactions"))
    }

    fn commit_transaction(&self) -> DbResult<()> {
        Err(unsupported(self.driver_id(), "transactions"))
    }

    fn rollback_transaction(&self) -> DbResult<()> {
        Err(unsupported(self.driver_id(), "transactions"))
    }

    fn update_table_cell(
        &self,
        _table_name: &str,
        _locator: &RowLocator,
        _column_name: &str,
        _new_value: &CellValue,
    ) -> DbResult<(Vec<CellValue>, RowLocator)> {
        Err(unsupported(self.driver_id(), "inline row editing"))
    }

    fn insert_table_row(&self, _table_name: &str, _values: &[(String, CellValue)]) -> DbResult<()> {
        Err(unsupported(self.driver_id(), "row insertion"))
    }

    fn delete_table_row(&self, _table_name: &str, _locator: &RowLocator) -> DbResult<()> {
        Err(unsupported(self.driver_id(), "row deletion"))
    }

    fn run_integrity_check(&self, _mode: IntegrityCheckMode) -> DbResult<IntegrityCheckReport> {
        Err(unsupported(self.driver_id(), "integrity checks"))
    }

    fn run_foreign_key_check(&self) -> DbResult<ForeignKeyCheckReport> {
        Err(unsupported(self.driver_id(), "foreign-key checks"))
    }

    fn backup_to(&self, _dest_path: &Path) -> DbResult<BackupReport> {
        Err(unsupported(self.driver_id(), "online database backup"))
    }

    fn restore_from(&mut self, _source_path: &Path) -> DbResult<RestoreReport> {
        Err(unsupported(self.driver_id(), "online database restore"))
    }

    fn import_csv(&self, _request: &CsvImportRequest) -> DbResult<CsvImportReport> {
        Err(unsupported(self.driver_id(), "CSV import"))
    }

    fn run_maintenance(&self, _op: &MaintenanceOperation) -> DbResult<MaintenanceReport> {
        Err(unsupported(self.driver_id(), "database maintenance"))
    }

    fn inspect_stats(&self, _kind: InspectionReportKind) -> DbResult<InspectionOutcome> {
        Err(unsupported(
            self.driver_id(),
            "database statistics inspection",
        ))
    }
}

#[cfg(test)]
#[path = "backend_tests.rs"]
mod tests;
