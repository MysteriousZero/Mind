use super::connection::MongoDatabase;
use crate::db::backend::{BackupReport, RestoreReport};
use crate::db::error::{DbError, DbResult};
use mongodb::options::Tls;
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
    let guard = TempConfigGuard(path);
    let escaped = escape_yaml_double_quoted(uri);
    writeln!(file, "uri: \"{escaped}\"").map_err(|e| {
        DbError::InvalidOperation(format!("Failed to write temporary MongoDB config: {e}"))
    })?;
    Ok(guard)
}

fn escape_yaml_double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

pub(super) fn check_mongo_tool(tool: &str) -> DbResult<()> {
    match Command::new(tool).arg("--version").output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(_) | Err(_) => Err(DbError::InvalidOperation(format!(
            "`{tool}` was not found in PATH. Install MongoDB Database Tools to use this feature."
        ))),
    }
}

fn verify_restore_matched_collections(
    active_db: &str,
    source_path: &Path,
    stderr: &str,
) -> DbResult<()> {
    let prefix = format!("{active_db}.");
    let matched = stderr.lines().any(|line| {
        (line.contains("restoring ") || line.contains("reading metadata for "))
            && line.contains(&prefix)
    });
    if !matched {
        return Err(DbError::InvalidOperation(format!(
            "No collections for database '{active_db}' were found in '{}'. Cross-database restore is not supported, or the archive contains no matching namespaces.",
            source_path.display()
        )));
    }
    Ok(())
}

fn apply_mongo_tool_tls_args(cmd: &mut Command, tls: Option<&Tls>) {
    if let Some(Tls::Enabled(opts)) = tls {
        cmd.arg("--tls");
        if let Some(ca) = &opts.ca_file_path {
            cmd.arg(format!("--tlsCAFile={}", ca.display()));
        }
        if opts.allow_invalid_certificates == Some(true) {
            cmd.arg("--tlsAllowInvalidCertificates");
        }
    }
}

impl MongoDatabase {
    pub fn backup_to(&self, dest_path: &Path) -> DbResult<BackupReport> {
        check_mongo_tool("mongodump")?;
        let started = Instant::now();
        let cfg_guard = write_secret_uri_config(&self.sanitized_or_raw_uri())?;

        let mut cmd = Command::new("mongodump");
        cmd.arg("--config")
            .arg(&cfg_guard.0)
            .arg("--db")
            .arg(&self.active_db)
            .arg(format!("--archive={}", dest_path.display()))
            .arg("--gzip");
        apply_mongo_tool_tls_args(&mut cmd, self.tls.as_ref());
        let output = cmd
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

        let mut cmd = Command::new("mongorestore");
        cmd.arg("--config")
            .arg(&cfg_guard.0)
            .arg("--drop")
            .arg(format!("--nsInclude={}.*", self.active_db))
            .arg(format!("--archive={}", source_path.display()))
            .arg("--gzip");
        apply_mongo_tool_tls_args(&mut cmd, self.tls.as_ref());
        let output = cmd.output().map_err(|e| {
            DbError::InvalidOperation(format!("Failed to launch mongorestore: {e}"))
        })?;

        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(DbError::InvalidOperation(format!(
                "mongorestore failed: {}",
                stderr.trim()
            )));
        }
        verify_restore_matched_collections(&self.active_db, source_path, &stderr)?;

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
    use super::{check_mongo_tool, escape_yaml_double_quoted, verify_restore_matched_collections};
    use std::path::Path;

    #[test]
    fn escapes_yaml_double_quoted_special_chars() {
        let raw = "mongodb://u:p\\a\"s\ns\r\t@host/db";
        assert_eq!(
            escape_yaml_double_quoted(raw),
            r#"mongodb://u:p\\a\"s\ns\r\t@host/db"#
        );
    }

    #[test]
    fn missing_external_mongo_tool_reports_actionable_error() {
        let err = check_mongo_tool("definitely_missing_mongodump_binary_xyz").unwrap_err();
        assert!(err.to_string().contains("MongoDB Database Tools"));
    }

    #[test]
    fn restore_verification_accepts_matching_db_collections() {
        let stderr = "2026-12-21T10:00:00.000+0000\treading metadata for appdb.users from archive\n\
                      2026-12-21T10:00:00.100+0000\tfinished restoring appdb.users (12 documents, 0 failures)\n\
                      2026-12-21T10:00:00.100+0000\t12 document(s) restored successfully. 0 document(s) failed to restore.";
        assert!(
            verify_restore_matched_collections("appdb", Path::new("/tmp/backup.archive"), stderr)
                .is_ok()
        );
    }

    #[test]
    fn restore_verification_rejects_mismatched_or_empty_archive() {
        let stderr = "2026-12-21T10:00:00.000+0000\tpreparing collections to restore from\n\
                      2026-12-21T10:00:00.100+0000\t0 document(s) restored successfully. 0 document(s) failed to restore.";
        let err = verify_restore_matched_collections(
            "other_db",
            Path::new("/tmp/backup.archive"),
            stderr,
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("Cross-database restore is not supported")
        );
    }
}
