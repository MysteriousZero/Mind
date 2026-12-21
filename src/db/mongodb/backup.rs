use super::connection::MongoDatabase;
use crate::db::backend::{BackupReport, RestoreReport};
use crate::db::error::{DbError, DbResult};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct TempConfigGuard(PathBuf);

impl Drop for TempConfigGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn write_secret_uri_config(uri: &str) -> DbResult<TempConfigGuard> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("mind_mongo_{}_{ts}.yaml", std::process::id()));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path).map_err(|e| {
        DbError::InvalidOperation(format!("Failed to create temporary MongoDB config: {e}"))
    })?;
    let escaped = uri.replace('"', "\\\"");
    writeln!(file, "uri: \"{escaped}\"").map_err(|e| {
        DbError::InvalidOperation(format!("Failed to write temporary MongoDB config: {e}"))
    })?;
    Ok(TempConfigGuard(path))
}

pub(super) fn check_mongo_tool(tool: &str) -> DbResult<()> {
    match Command::new(tool).arg("--version").output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(_) | Err(_) => Err(DbError::InvalidOperation(format!(
            "`{tool}` was not found in PATH. Install MongoDB Database Tools to use this feature."
        ))),
    }
}

impl MongoDatabase {
    pub fn backup_to(&self, dest_path: &Path) -> DbResult<BackupReport> {
        check_mongo_tool("mongodump")?;
        let started = Instant::now();
        let cfg_guard = write_secret_uri_config(&self.sanitized_or_raw_uri())?;

        let output = Command::new("mongodump")
            .arg("--config")
            .arg(&cfg_guard.0)
            .arg("--db")
            .arg(&self.active_db)
            .arg(format!("--archive={}", dest_path.display()))
            .arg("--gzip")
            .output()
            .map_err(|e| DbError::InvalidOperation(format!("Failed to launch mongodump: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DbError::InvalidOperation(format!(
                "mongodump failed: {}",
                stderr.trim()
            )));
        }

        let bytes = fs::metadata(dest_path).map(|m| m.len()).unwrap_or(0);
        Ok(BackupReport {
            destination: dest_path.to_path_buf(),
            bytes,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    pub fn restore_from(&mut self, source_path: &Path) -> DbResult<RestoreReport> {
        check_mongo_tool("mongorestore")?;
        if !source_path.is_file() {
            return Err(DbError::InvalidOperation(format!(
                "Backup archive not found: {}",
                source_path.display()
            )));
        }

        let started = Instant::now();
        let cfg_guard = write_secret_uri_config(&self.sanitized_or_raw_uri())?;

        let output = Command::new("mongorestore")
            .arg("--config")
            .arg(&cfg_guard.0)
            .arg("--drop")
            .arg(format!("--nsInclude={}.*", self.active_db))
            .arg(format!("--archive={}", source_path.display()))
            .arg("--gzip")
            .output()
            .map_err(|e| {
                DbError::InvalidOperation(format!("Failed to launch mongorestore: {e}"))
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DbError::InvalidOperation(format!(
                "mongorestore failed: {}",
                stderr.trim()
            )));
        }

        let schema = self.load_schema_snapshot();
        Ok(RestoreReport {
            source: source_path.to_path_buf(),
            schema,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::check_mongo_tool;

    #[test]
    fn missing_external_mongo_tool_reports_actionable_error() {
        let err = check_mongo_tool("definitely_missing_mongodump_binary_xyz").unwrap_err();
        assert!(err.to_string().contains("MongoDB Database Tools"));
    }
}
