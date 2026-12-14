use super::connection::Database;
use crate::db::backend::{
    ForeignKeyCheckReport, ForeignKeyViolation, IntegrityCheckMode, IntegrityCheckReport,
};
use crate::db::error::DbResult;
use std::time::Instant;

fn pragma_sql(mode: IntegrityCheckMode) -> &'static str {
    match mode {
        IntegrityCheckMode::Quick => "PRAGMA quick_check;",
        IntegrityCheckMode::Full => "PRAGMA integrity_check;",
    }
}

impl Database {
    /// Runs `PRAGMA integrity_check` or `PRAGMA quick_check` on the active connection.
    pub fn run_integrity_check(&self, mode: IntegrityCheckMode) -> DbResult<IntegrityCheckReport> {
        let started = Instant::now();
        let mut statement = self.connection.prepare(pragma_sql(mode))?;
        let mut rows = statement.query([])?;
        let mut messages = Vec::new();
        while let Some(row) = rows.next()? {
            let line: String = row.get(0)?;
            messages.push(line);
        }

        let ok = messages.len() == 1 && messages[0].eq_ignore_ascii_case("ok");
        let issues = if ok { Vec::new() } else { messages };

        Ok(IntegrityCheckReport {
            mode,
            ok,
            issues,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Queries `PRAGMA foreign_keys` and runs `PRAGMA foreign_key_check` across the database.
    pub fn run_foreign_key_check(&self) -> DbResult<ForeignKeyCheckReport> {
        let started = Instant::now();
        let enforcement_enabled = self
            .connection
            .query_row("PRAGMA foreign_keys;", [], |row| row.get::<_, i64>(0))?
            != 0;

        let mut statement = self.connection.prepare("PRAGMA foreign_key_check;")?;
        let mut rows = statement.query([])?;
        let mut violations = Vec::new();
        while let Some(row) = rows.next()? {
            violations.push(ForeignKeyViolation {
                table: row.get(0)?,
                rowid: row.get(1)?,
                parent: row.get(2)?,
                fkid: row.get(3)?,
            });
        }

        Ok(ForeignKeyCheckReport {
            enforcement_enabled,
            violations,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn test_db(sql: &str) -> Database {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(sql).expect("seed db");
        Database { connection: conn }
    }

    #[test]
    fn integrity_and_quick_check_report_ok_on_healthy_db() {
        let db = test_db(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
             INSERT INTO items (name) VALUES ('alpha'), ('beta');",
        );

        let quick = db
            .run_integrity_check(IntegrityCheckMode::Quick)
            .expect("quick check should run");
        assert!(quick.ok);
        assert!(quick.issues.is_empty());

        let full = db
            .run_integrity_check(IntegrityCheckMode::Full)
            .expect("full integrity check should run");
        assert!(full.ok);
        assert!(full.issues.is_empty());
    }

    #[test]
    fn foreign_key_check_detects_rowid_and_without_rowid_violations() {
        let db = test_db(
            "PRAGMA foreign_keys = OFF;
             CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             CREATE TABLE books (
                 id INTEGER PRIMARY KEY,
                 author_id INTEGER REFERENCES authors(id)
             );
             CREATE TABLE tags (
                 book_id INTEGER NOT NULL REFERENCES books(id),
                 tag TEXT NOT NULL,
                 PRIMARY KEY (book_id, tag)
             ) WITHOUT ROWID;
             INSERT INTO authors (id, name) VALUES (1, 'Ada');
             INSERT INTO books (id, author_id) VALUES (10, 999);
             INSERT INTO tags (book_id, tag) VALUES (404, 'rust');",
        );

        let report = db
            .run_foreign_key_check()
            .expect("foreign_key_check should run");
        assert!(!report.enforcement_enabled);
        assert_eq!(report.violations.len(), 2);

        let book_violation = report
            .violations
            .iter()
            .find(|v| v.table == "books")
            .expect("books violation");
        assert_eq!(book_violation.rowid, Some(10));
        assert_eq!(book_violation.parent, "authors");

        let tag_violation = report
            .violations
            .iter()
            .find(|v| v.table == "tags")
            .expect("tags violation");
        assert_eq!(tag_violation.rowid, None);
        assert_eq!(tag_violation.parent, "books");

        db.connection
            .execute_batch(
                "DELETE FROM tags;
                 DELETE FROM books;
                 PRAGMA foreign_keys = ON;",
            )
            .expect("clean up violations");

        let clean = db
            .run_foreign_key_check()
            .expect("foreign_key_check after cleanup");
        assert!(clean.enforcement_enabled);
        assert!(clean.violations.is_empty());
    }
}
