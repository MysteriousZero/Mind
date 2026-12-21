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

---

## Upcoming Engines & Planned Work

- [x] **MySQL** driver backend, TLS, keyring, admin/maintenance actions, CSV import, and SQL dialect support
- [ ] **MariaDB** dedicated driver branding/dialect polish
- [ ] **DuckDB** local analytics backend support
- [x] **MongoDB** driver backend, TLS, keyring, collection browsing/CRUD, and command execution
- [ ] **Redis** inspection backend (matching upcoming tab in `Connect`)
- [ ] SSH tunnel support for remote network database servers
- [ ] Release packaging (AppImage / Flatpak / AUR metadata and signed release artifacts)
