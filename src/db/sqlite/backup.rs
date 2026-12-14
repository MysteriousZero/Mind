use super::connection::Database;
use crate::db::backend::{BackupReport, RestoreReport};
use crate::db::error::{DbError, DbResult};
use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const BACKUP_PAGES_PER_STEP: i32 = 256;
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn io_error(context: &str, err: io::Error) -> DbError {
    DbError::InvalidOperation(format!("{context}: {err}"))
}

fn paths_refer_to_same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn unique_temp_backup_path(dest: &Path) -> DbResult<PathBuf> {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stem = dest
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| DbError::InvalidOperation("Invalid backup destination path.".to_string()))?;

    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    Ok(parent.join(format!(
        ".{stem}.mind-backup-{}-{seq}.tmp",
        std::process::id()
    )))
}

fn remove_sqlite_sidecar_files(db_path: &Path) {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut os = db_path.as_os_str().to_os_string();
        os.push(suffix);
        let sidecar = PathBuf::from(os);
        let _ = fs::remove_file(sidecar);
    }
}

impl Database {
    /// Returns the file path of the `main` SQLite database, if file-backed.
    pub fn main_database_file(&self) -> Option<PathBuf> {
        let mut stmt = self.connection.prepare("PRAGMA database_list;").ok()?;
        let mut rows = stmt.query([]).ok()?;
        while let Some(row) = rows.next().ok()? {
            let name: String = row.get(1).ok()?;
            let file: String = row.get(2).ok()?;
            if name == "main" && !file.is_empty() {
                return Some(PathBuf::from(file));
            }
        }
        None
    }

    /// Creates a consistent online backup of the active `main` database at `dest_path`.
    pub fn backup_to(&self, dest_path: &Path) -> DbResult<BackupReport> {
        if let Some(current_path) = self.main_database_file()
            && paths_refer_to_same_file(&current_path, dest_path)
        {
            return Err(DbError::InvalidOperation(
                "Backup destination cannot be the currently open database file.".to_string(),
            ));
        }

        let parent = dest_path.parent().unwrap_or_else(|| Path::new("."));
        if !parent.is_dir() {
            return Err(DbError::InvalidOperation(format!(
                "Destination directory does not exist: {}",
                parent.display()
            )));
        }

        let started = Instant::now();
        let temp_path = unique_temp_backup_path(dest_path)?;
        let _ = fs::remove_file(&temp_path);

        let backup_result = (|| -> DbResult<()> {
            let mut dest_conn = Connection::open(&temp_path)?;
            {
                let backup = Backup::new(&self.connection, &mut dest_conn)?;
                backup.run_to_completion(BACKUP_PAGES_PER_STEP, Duration::ZERO, None)?;
            }
            drop(dest_conn);
            remove_sqlite_sidecar_files(&temp_path);
            Ok(())
        })();

        if let Err(error) = backup_result {
            let _ = fs::remove_file(&temp_path);
            remove_sqlite_sidecar_files(&temp_path);
            return Err(error);
        }

        remove_sqlite_sidecar_files(dest_path);
        if let Err(err) = fs::rename(&temp_path, dest_path) {
            let _ = fs::remove_file(&temp_path);
            return Err(io_error("Failed to save backup file", err));
        }

        let bytes = fs::metadata(dest_path)
            .map_err(|err| io_error("Failed to read backup metadata", err))?
            .len();

        Ok(BackupReport {
            destination: dest_path.to_path_buf(),
            bytes,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Restores the contents of `source_path` into the active `main` database using SQLite online backup.
    pub fn restore_from(&mut self, source_path: &Path) -> DbResult<RestoreReport> {
        if !source_path.is_file() {
            return Err(DbError::InvalidOperation(format!(
                "Backup file does not exist: {}",
                source_path.display()
            )));
        }

        if let Some(current_path) = self.main_database_file()
            && paths_refer_to_same_file(&current_path, source_path)
        {
            return Err(DbError::InvalidOperation(
                "Cannot restore a database file onto itself.".to_string(),
            ));
        }

        if self.in_transaction() {
            return Err(DbError::InvalidOperation(
                "Commit or roll back the active transaction before restoring.".to_string(),
            ));
        }

        let started = Instant::now();
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let source_conn = Connection::open_with_flags(source_path, flags)?;

        // Validate that the chosen file is a healthy SQLite database before touching main.
        {
            let mut stmt = source_conn.prepare("PRAGMA quick_check;").map_err(|err| {
                DbError::InvalidOperation(format!(
                    "Selected file is not a valid SQLite database: {err}"
                ))
            })?;
            let mut rows = stmt.query([]).map_err(|err| {
                DbError::InvalidOperation(format!(
                    "Selected file is not a valid SQLite database: {err}"
                ))
            })?;
            let mut messages = Vec::new();
            while let Some(row) = rows.next()? {
                messages.push(row.get::<_, String>(0)?);
            }
            let ok = messages.len() == 1 && messages[0].eq_ignore_ascii_case("ok");
            if !ok {
                return Err(DbError::InvalidOperation(format!(
                    "Backup failed quick integrity check: {}",
                    messages.join("; ")
                )));
            }
        }

        {
            let backup = Backup::new(&source_conn, &mut self.connection)?;
            backup.run_to_completion(BACKUP_PAGES_PER_STEP, Duration::ZERO, None)?;
        }
        drop(source_conn);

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
    use super::*;
    use crate::db::backend::IntegrityCheckMode;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "mind_backup_test_{label}_{}_{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn backup_to_creates_consistent_snapshot_and_rejects_self_overwrite() {
        let dir = TempDirGuard::new("backup");
        let live_path = dir.path.join("live.db");
        let backup_path = dir.path.join("snapshot.db");

        let db = Database::open(&live_path).expect("open live db");
        db.execute("CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL);")
            .expect("create table");
        db.execute("INSERT INTO notes (body) VALUES ('before-backup');")
            .expect("seed row");

        // Backing up onto the open DB itself must be rejected.
        let self_err = db.backup_to(&live_path).expect_err("self-backup must fail");
        assert!(self_err.to_string().contains("currently open"));

        let report = db.backup_to(&backup_path).expect("backup succeeds");
        assert_eq!(report.destination, backup_path);
        assert!(report.bytes > 0);

        // Mutate the live DB after taking the backup to ensure the backup is isolated.
        db.execute("INSERT INTO notes (body) VALUES ('after-backup');")
            .expect("insert post-backup row");

        let restored_view = Database::open(&backup_path).expect("open backup");
        let check = restored_view
            .run_integrity_check(IntegrityCheckMode::Full)
            .expect("integrity check");
        assert!(check.ok);

        let result = restored_view
            .execute("SELECT body FROM notes ORDER BY id;")
            .expect("query backup");
        assert_eq!(result.rows.len(), 1);
    }

    #[test]
    fn restore_from_replaces_database_and_rejects_invalid_backup() {
        let dir = TempDirGuard::new("restore");
        let live_path = dir.path.join("live.db");
        let backup_path = dir.path.join("v1.db");
        let bogus_path = dir.path.join("not-sqlite.db");
        fs::write(&bogus_path, b"this is definitely not sqlite").expect("write bogus file");

        let mut db = Database::open(&live_path).expect("open live db");
        db.execute("CREATE TABLE v1 (id INTEGER PRIMARY KEY, val TEXT);")
            .expect("create v1");
        db.execute("INSERT INTO v1 (val) VALUES ('original');")
            .expect("seed v1");
        db.backup_to(&backup_path).expect("backup v1");

        // Evolve live DB to v2 state.
        db.execute("DROP TABLE v1;").expect("drop v1");
        db.execute("CREATE TABLE v2 (id INTEGER PRIMARY KEY);")
            .expect("create v2");

        // Invalid backup must fail without modifying live v2 state.
        assert!(db.restore_from(&bogus_path).is_err());
        let schema_before = db.load_schema_snapshot().expect("schema intact");
        assert!(schema_before.tables.iter().any(|t| t.name == "v2"));

        // Valid backup restores v1 and removes v2.
        let report = db.restore_from(&backup_path).expect("restore v1");
        let schema_after = report.schema.expect("reloaded schema");
        assert!(schema_after.tables.iter().any(|t| t.name == "v1"));
        assert!(!schema_after.tables.iter().any(|t| t.name == "v2"));

        let res = db
            .execute("SELECT val FROM v1;")
            .expect("query restored v1");
        assert_eq!(res.rows.len(), 1);

        // Restoring over self must be rejected.
        assert!(db.restore_from(&live_path).is_err());
    }
}
