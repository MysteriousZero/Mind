use super::connection::MySqlDatabase;
use super::tls::{MySqlSslMode, MySqlTlsConfig};
use crate::db::backend::{BackupReport, RestoreReport};
use crate::db::error::{DbError, DbResult};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub(super) struct MySqlBackupParams {
    pub host: String,
    pub port: u16,
    pub database: Option<String>,
    pub user: String,
    pub password: String,
    pub tls: MySqlTlsConfig,
}

struct TempMySqlCnfGuard(PathBuf);

impl Drop for TempMySqlCnfGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn escape_mysql_option_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn mysql_ssl_mode_cli_value(mode: MySqlSslMode) -> &'static str {
    match mode {
        MySqlSslMode::Disable => "DISABLED",
        MySqlSslMode::Prefer => "PREFERRED",
        MySqlSslMode::Require => "REQUIRED",
        MySqlSslMode::VerifyCa => "VERIFY_CA",
        MySqlSslMode::VerifyFull => "VERIFY_IDENTITY",
    }
}

fn write_mysql_defaults_file(
    params: &MySqlBackupParams,
    is_mariadb: bool,
) -> DbResult<TempMySqlCnfGuard> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("mind_mycnf_{}_{ts}.cnf", std::process::id()));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&path)
        .map_err(|e| DbError::InvalidOperation(format!("Failed to create temp my.cnf: {e}")))?;
    let guard = TempMySqlCnfGuard(path);

    writeln!(file, "[client]")
        .and_then(|_| writeln!(file, "protocol=TCP"))
        .and_then(|_| writeln!(file, "host=\"{}\"", escape_mysql_option_value(&params.host)))
        .and_then(|_| writeln!(file, "port={}", params.port))
        .and_then(|_| writeln!(file, "user=\"{}\"", escape_mysql_option_value(&params.user)))
        .and_then(|_| {
            if !params.password.is_empty() {
                writeln!(
                    file,
                    "password=\"{}\"",
                    escape_mysql_option_value(&params.password)
                )
            } else {
                Ok(())
            }
        })
        .and_then(|_| {
            if is_mariadb {
                match params.tls.mode {
                    MySqlSslMode::Disable => writeln!(file, "ssl=0"),
                    MySqlSslMode::Prefer => Ok(()),
                    MySqlSslMode::Require | MySqlSslMode::VerifyCa => writeln!(file, "ssl=1"),
                    MySqlSslMode::VerifyFull => writeln!(file, "ssl=1")
                        .and_then(|_| writeln!(file, "ssl-verify-server-cert=1")),
                }
            } else {
                writeln!(
                    file,
                    "ssl-mode={}",
                    mysql_ssl_mode_cli_value(params.tls.mode)
                )
            }
        })
        .and_then(|_| {
            if params.tls.mode.uses_root_cert()
                && let Some(ref ca) = params.tls.root_cert_path
            {
                writeln!(
                    file,
                    "ssl-ca=\"{}\"",
                    escape_mysql_option_value(&ca.to_string_lossy())
                )
            } else {
                Ok(())
            }
        })
        .map_err(|e| DbError::InvalidOperation(format!("Failed to write temp my.cnf: {e}")))?;

    Ok(guard)
}

pub(super) fn check_mysql_tool(tool: &str) -> DbResult<bool> {
    match Command::new(tool).arg("--version").output() {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            Ok(stdout.contains("MariaDB"))
        }
        Ok(_) | Err(_) => Err(DbError::InvalidOperation(format!(
            "`{tool}` was not found in PATH. Install MySQL client tools to use this feature."
        ))),
    }
}

impl MySqlDatabase {
    fn require_backup_database(&self) -> DbResult<&str> {
        self.backup_params
            .database
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DbError::InvalidOperation(
                    "Select a MySQL database before running backup or restore.".into(),
                )
            })
    }

    pub fn backup_to(&self, dest_path: &Path) -> DbResult<BackupReport> {
        if self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "Commit or roll back the active transaction before backing up.".into(),
            ));
        }
        let database = self.require_backup_database()?;
        let is_mariadb = check_mysql_tool("mysqldump")?;
        let started = Instant::now();
        let cnf = write_mysql_defaults_file(&self.backup_params, is_mariadb)?;

        let output = Command::new("mysqldump")
            .arg(format!("--defaults-extra-file={}", cnf.0.display()))
            .arg("--single-transaction")
            .arg("--routines")
            .arg("--triggers")
            .arg(format!("--result-file={}", dest_path.display()))
            .arg(database)
            .output()
            .map_err(|e| DbError::InvalidOperation(format!("Failed to launch mysqldump: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DbError::InvalidOperation(format!(
                "mysqldump failed: {}",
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
        if self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "Commit or roll back the active transaction before restoring.".into(),
            ));
        }
        let database = self.require_backup_database()?;
        let is_mariadb = check_mysql_tool("mysql")?;
        if !source_path.is_file() {
            return Err(DbError::InvalidOperation(format!(
                "Backup SQL file not found: {}",
                source_path.display()
            )));
        }

        let started = Instant::now();
        let cnf = write_mysql_defaults_file(&self.backup_params, is_mariadb)?;
        let file = File::open(source_path)
            .map_err(|e| DbError::InvalidOperation(format!("Failed to open backup file: {e}")))?;

        let output = Command::new("mysql")
            .arg(format!("--defaults-extra-file={}", cnf.0.display()))
            .arg(database)
            .stdin(Stdio::from(file))
            .output()
            .map_err(|e| DbError::InvalidOperation(format!("Failed to launch mysql: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DbError::InvalidOperation(format!(
                "mysql restore failed: {}",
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
    use super::{check_mysql_tool, escape_mysql_option_value, mysql_ssl_mode_cli_value};
    use crate::db::mysql::tls::MySqlSslMode;

    #[test]
    fn escapes_mysql_cnf_values_and_maps_ssl_modes() {
        assert_eq!(escape_mysql_option_value("p\"a\\s\ns"), r#"p\"a\\s\ns"#);
        assert_eq!(mysql_ssl_mode_cli_value(MySqlSslMode::Disable), "DISABLED");
        assert_eq!(mysql_ssl_mode_cli_value(MySqlSslMode::Prefer), "PREFERRED");
        assert_eq!(mysql_ssl_mode_cli_value(MySqlSslMode::Require), "REQUIRED");
        assert_eq!(
            mysql_ssl_mode_cli_value(MySqlSslMode::VerifyCa),
            "VERIFY_CA"
        );
        assert_eq!(
            mysql_ssl_mode_cli_value(MySqlSslMode::VerifyFull),
            "VERIFY_IDENTITY"
        );
    }

    #[test]
    fn missing_mysql_tool_reports_actionable_error() {
        let err = check_mysql_tool("definitely_missing_mysqldump_xyz").unwrap_err();
        assert!(err.to_string().contains("MySQL client tools"));
    }
}
