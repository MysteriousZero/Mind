use super::connection::PostgresDatabase;
use crate::db::backend::{BackupReport, ConnectionConfig, RestoreReport};
use crate::db::error::{DbError, DbResult};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub(super) struct PgBackupParams {
    pub host: String,
    pub port: String,
    pub database: String,
    pub user: String,
    pub password: String,
    pub sslrootcert: Option<String>,
}

impl PgBackupParams {
    pub fn from_config(config: &ConnectionConfig) -> Self {
        let host = config
            .param("host")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("localhost")
            .to_string();
        let port = config
            .param("port")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("5432")
            .to_string();
        let database = config
            .param("database")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("postgres")
            .to_string();
        let user = config
            .param("user")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("postgres")
            .to_string();
        let password = config.param("password").unwrap_or("").to_string();
        let sslrootcert = config
            .param("sslrootcert")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Self {
            host,
            port,
            database,
            user,
            password,
            sslrootcert,
        }
    }
}

struct TempPgPassGuard(PathBuf);

impl Drop for TempPgPassGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn escape_pgpass_field(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\:"),
            '\n' | '\r' => {}
            other => out.push(other),
        }
    }
    out
}

fn write_pgpass_file(params: &PgBackupParams) -> DbResult<TempPgPassGuard> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("mind_pgpass_{}_{ts}", std::process::id()));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path).map_err(|e| {
        DbError::InvalidOperation(format!("Failed to create temp pgpass file: {e}"))
    })?;
    let guard = TempPgPassGuard(path);
    writeln!(
        file,
        "{}:{}:{}:{}:{}",
        escape_pgpass_field(&params.host),
        escape_pgpass_field(&params.port),
        escape_pgpass_field(&params.database),
        escape_pgpass_field(&params.user),
        escape_pgpass_field(&params.password),
    )
    .map_err(|e| DbError::InvalidOperation(format!("Failed to write temp pgpass file: {e}")))?;
    Ok(guard)
}

pub(super) fn check_pg_tool(tool: &str) -> DbResult<()> {
    match Command::new(tool).arg("--version").output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(_) | Err(_) => Err(DbError::InvalidOperation(format!(
            "`{tool}` was not found in PATH. Install PostgreSQL client tools to use this feature."
        ))),
    }
}

impl PostgresDatabase {
    fn apply_pg_tool_env(&self, cmd: &mut Command, pgpass_path: &Path) {
        cmd.env("PGPASSFILE", pgpass_path)
            .env("PGSSLMODE", self.tls.mode.as_str());
        if let Some(ref ca) = self.backup_params.sslrootcert {
            cmd.env("PGSSLROOTCERT", ca);
        }
    }

    pub fn backup_to(&self, dest_path: &Path) -> DbResult<BackupReport> {
        if self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "Commit or roll back the active transaction before backing up.".into(),
            ));
        }
        check_pg_tool("pg_dump")?;
        let started = Instant::now();
        let pgpass = write_pgpass_file(&self.backup_params)?;

        let mut cmd = Command::new("pg_dump");
        cmd.arg("--format=custom")
            .arg("--no-owner")
            .arg("--no-privileges")
            .arg("--host")
            .arg(&self.backup_params.host)
            .arg("--port")
            .arg(&self.backup_params.port)
            .arg("--username")
            .arg(&self.backup_params.user)
            .arg("--dbname")
            .arg(&self.backup_params.database)
            .arg("--file")
            .arg(dest_path);
        self.apply_pg_tool_env(&mut cmd, &pgpass.0);

        let output = cmd
            .output()
            .map_err(|e| DbError::InvalidOperation(format!("Failed to launch pg_dump: {e}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DbError::InvalidOperation(format!(
                "pg_dump failed: {}",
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
        check_pg_tool("pg_restore")?;
        if !source_path.is_file() {
            return Err(DbError::InvalidOperation(format!(
                "Backup archive not found: {}",
                source_path.display()
            )));
        }

        let started = Instant::now();
        let pgpass = write_pgpass_file(&self.backup_params)?;

        let mut cmd = Command::new("pg_restore");
        cmd.arg("--clean")
            .arg("--if-exists")
            .arg("--no-owner")
            .arg("--no-privileges")
            .arg("--host")
            .arg(&self.backup_params.host)
            .arg("--port")
            .arg(&self.backup_params.port)
            .arg("--username")
            .arg(&self.backup_params.user)
            .arg("--dbname")
            .arg(&self.backup_params.database)
            .arg(source_path);
        self.apply_pg_tool_env(&mut cmd, &pgpass.0);

        let output = cmd
            .output()
            .map_err(|e| DbError::InvalidOperation(format!("Failed to launch pg_restore: {e}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DbError::InvalidOperation(format!(
                "pg_restore failed: {}",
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
    use super::{PgBackupParams, check_pg_tool, escape_pgpass_field};
    use crate::db::backend::ConnectionConfig;

    #[test]
    fn escapes_pgpass_special_characters() {
        assert_eq!(escape_pgpass_field("p:ss\\w\nd"), r"p\:ss\\wd");
    }

    #[test]
    fn missing_pg_tool_reports_actionable_error() {
        let err = check_pg_tool("definitely_missing_pg_dump_xyz").unwrap_err();
        assert!(err.to_string().contains("PostgreSQL client tools"));
    }

    #[test]
    fn extracts_pg_backup_params_with_defaults() {
        let cfg = ConnectionConfig::new("postgres")
            .with_param("host", "db.local")
            .with_param("user", "alice")
            .with_param("database", "shop");
        let params = PgBackupParams::from_config(&cfg);
        assert_eq!(params.host, "db.local");
        assert_eq!(params.port, "5432");
        assert_eq!(params.user, "alice");
        assert_eq!(params.database, "shop");
    }
}
