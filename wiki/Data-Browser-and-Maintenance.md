# Data Browser and Maintenance

## Data Browser

- Browse tables with configurable page sizes (**Settings → Rows per page**, 25–500 rows).
- Sort columns, filter/search rows, edit cells inline (with explicit `NULL` support), and insert or
  delete rows.
- Safe row targeting uses primary keys (single or composite), SQLite `rowid` where available,
  immutable BSON `_id` locators for MongoDB (preserving exact BSON types without coercing 24-hex
  strings to `ObjectId`), and keeps read-only / keyless SQL tables protected from ambiguous writes.
- For MongoDB, right-click any cell and choose **Inspect / Edit JSON…** to inspect or edit nested
  documents and arrays; dotted and `$`-prefixed field names are blocked from inline `$set` edits.

---

## Export & Import

- **Export results:** Save query outputs or table views to **CSV** or **JSON**.
- **Import CSV:** Load RFC 4180 CSV files with automatic delimiter detection (comma, semicolon, tab),
  type inference for new tables, header mapping for existing tables, and transactional rollback on
  row errors.

---

## Diagnostics, Backup & Maintenance

Open the **Database** menu for engine maintenance and inspection tools:

- **SQLite:**
  - `PRAGMA integrity_check` and `PRAGMA quick_check`
  - `PRAGMA foreign_key_check`
  - Online Snapshot Backup and Restore (`rusqlite::backup`)
  - `ANALYZE`, `VACUUM`, `REINDEX`, and database size inspection
- **PostgreSQL:**
  - `ANALYZE`, `VACUUM`, `VACUUM (ANALYZE)`, `REINDEX`, and `REFRESH MATERIALIZED VIEW`
  - External **Backup & Restore** via `pg_dump` (`--format=custom`) and `pg_restore` (`--clean --if-exists`) using temporary `0600` `PGPASSFILE` credentials and `PGSSLMODE`/`PGSSLROOTCERT`.
  - Read-only **Administration** views: Database Size, Table & Index Sizes, Active Connections &
    Queries, Idle-in-Transaction Sessions, Locks & Blocking Queries, Table Scan Statistics, Index
    Usage Statistics, and Unused Indexes.
- **MySQL:**
  - `ANALYZE TABLE`, `OPTIMIZE TABLE`, and `CHECK TABLE` (`REPAIR TABLE` can be run manually in
    the SQL editor)
  - External **Backup & Restore** via `mysqldump` and `mysql` using temporary `0600` `--defaults-extra-file` credentials and TLS options.
  - Read-only **Administration** views: Database Size, Table & Index Sizes, Active Processes,
    Locks, Table Scan Statistics, Index Usage, and Unused Indexes.
- **MongoDB:**
  - **MongoDB Collections & Indexes…** dialog for creating, renaming, and dropping collections and
    creating/dropping indexes (with confirmation for destructive actions).
  - External **Backup & Restore** via `mongodump` / `mongorestore` (`--archive --gzip`) using
    temporary `0600` config files and effective TLS flags.
  - Read-only **Administration** views: `dbStats`, `collStats`, `currentOp`, `$indexStats` (usage
    and unused indexes), and `serverStatus`.
