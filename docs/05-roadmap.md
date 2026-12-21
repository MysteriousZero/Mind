# Engineering Roadmap

## Completed Milestones

### Phase 1 — Core SQLite IDE
- [x] SQLite workspace with multi-tab SQL editor, results grid, and Schema Explorer
- [x] CSV and JSON query result export
- [x] Explicit transaction controls (`BEGIN`, `COMMIT`, `ROLLBACK`) and state indicators
- [x] Database integrity (`integrity_check`, `quick_check`) and foreign-key checks
- [x] Online SQLite backup / restore (`rusqlite::backup`)
- [x] RFC 4180 CSV table import with delimiter detection and type inference

### Phase 2 — Developer Workflow
- [x] Query parameter / bind-variable extraction and prompt dialog
- [x] Per-connection editor session recovery and unsaved-tab guards
- [x] Inline find and replace
- [x] Settings panel with customizable shortcuts, conflict detection, toggles, and theming

### Phase 3 — Multi-Backend Architecture
- [x] Object-safe `DatabaseBackend` trait, `DriverRegistry`, and `DbSession` abstraction
- [x] PostgreSQL backend driver with full query execution, browsing, and CRUD

### Phase 4 — Dialect Parity & PostgreSQL Depth
- [x] Dialect-aware SQL lexer, formatter, diagnostics, completion catalogs, and scope resolver
- [x] PostgreSQL TLS/SSL (`rustls`) and OS keyring (`org.freedesktop.secrets`) integration
- [x] Schema-grouped Explorer & ERD (views, materialized views, foreign tables, functions,
      procedures, sequences, enums/domains/composites)
- [x] SQLite & PostgreSQL maintenance actions (`ANALYZE`, `VACUUM`, `REINDEX`, `REFRESH MATERIALIZED VIEW`)
- [x] Read-only PostgreSQL Administration views (`pg_stat_activity`, locks, sizes, index stats)
- [x] Redesigned `Open` / `Connect` dialogs (Devicon DBMS tabs) and compact `View` popover

### Phase 5 — Multi-Engine Expansion & Packaging Workflows
- [x] **MySQL** driver backend, TLS (`mysql` + `rustls`), OS keyring, admin/maintenance actions, `mysqldump`/`mysql` backup/restore, CSV import, SQL dialect support, and Testcontainers live suite
- [x] **PostgreSQL** `pg_dump`/`pg_restore` backup/restore and Testcontainers live suite
- [x] **MongoDB** driver backend, TLS (`rustls`), OS keyring, URI sanitization, MQL parser/splitter/editor, Go to Definition (`F12` collections/views), BSON-preserving CRUD, `ClientSession` transactions, `mongodump`/`mongorestore` backup/restore, and Testcontainers live suite
- [x] Automated CI/CD packaging workflows for **DEB**, **RPM**, **Flatpak**, **Snap**, and **Windows** (`.github/workflows/`)

---

## Upcoming Engines & Planned Work

- [ ] **MariaDB** dedicated driver branding/dialect polish
- [ ] **DuckDB** local analytics backend support
- [ ] **Redis** inspection backend (matching upcoming tab in `Connect`)
- [ ] **SQL Server** backend support (matching upcoming tab in `Connect`)
- [ ] SSH tunnel support for remote network database servers
- [ ] Additional release packaging (AppImage, AUR metadata, and signed release artifacts)
