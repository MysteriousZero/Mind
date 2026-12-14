# Data Browser and Maintenance

## Data Browser

- Browse tables with configurable page sizes (**Settings → Rows per page**, 25–500 rows).
- Sort columns, filter/search rows, edit cells inline (with explicit `NULL` support), and insert or
  delete rows.
- Safe row targeting uses primary keys (single or composite), SQLite `rowid` where available, and
  keeps read-only / keyless PostgreSQL tables protected from ambiguous writes.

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
  - Read-only **Administration** views: Database Size, Table & Index Sizes, Active Connections &
    Queries, Idle-in-Transaction Sessions, Locks & Blocking Queries, Table Scan Statistics, Index
    Usage Statistics, and Unused Indexes.
