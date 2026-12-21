# Changelog

All notable changes to Mind will be documented in this file.

The format loosely follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.0] - 2026-12-21

### Added
- **Multi-backend engine abstraction (`DatabaseBackend`, `DriverRegistry`, `DbSession`):**
  - Bundled SQLite backend via `rusqlite` with online backup, restore, integrity checks, and
    foreign-key violation inspection.
  - PostgreSQL backend via `postgres` + `rustls` with configurable SSL modes (`disable`,
    `prefer`, `require`, `verify-ca`, `verify-full`), optional Root CA PEM selection, and
    OS keyring password storage via `org.freedesktop.secrets`.
  - MySQL backend via `mysql` + `rustls` with TLS modes, OS keyring integration, schema/admin
    inspection, CSV import, and SQL dialect support.
  - MongoDB backend via `mongodb` (`rustls-tls`, `dns-resolver`) with Host/Port and URI
    (`mongodb://` / `mongodb+srv://`) connections, URI credential sanitization, safe MQL
    lexer/parser, canonical Extended JSON BSON fidelity, `ClientSession` transactions,
    sampled schema inference, collection/index management dialog, `mongodump`/`mongorestore`
    backup/restore integration, and MQL editor completion/diagnostics/formatting.
- **Connection management UX:**
  - `Connect` (`Ctrl+K`) dialog with Devicon DBMS tabs (SQLite, PostgreSQL, MySQL, MongoDB, and
    upcoming engines) and `Open` (`Ctrl+O`) searchable recent/saved connection picker.
  - Status bar connection switcher with pin, edit, and remove actions.
- **Dialect-aware SQL workspace:**
  - Multi-tab GtkSourceView 5 editor with dirty state tracking, session recovery, bind variable
    prompts, find/replace, SQL formatting, local + server diagnostics, schema autocomplete, and
    Go to Definition (`F12`).
  - Transaction controls (`BEGIN`, `COMMIT`, `ROLLBACK`) with active transaction indicators and
    confirmation guards.
- **Schema Explorer & Interactive ERD:**
  - Schema-grouped object trees for SQLite, PostgreSQL, and MySQL (including views, materialized views,
    foreign tables, indexes, triggers, functions, procedures, sequences, and enums/domains), plus
    sampled schema inference and index inspection for MongoDB.
  - Interactive ERD tab with automatic layout, node dragging, panning, zooming, and schema
    filtering.
- **Data Browser, Import/Export & Maintenance:**
  - Paginated data browser with sorting, search, inline editing, insert/delete dialogs, CSV/JSON
    export, and RFC 4180 CSV import.
  - Database maintenance (`ANALYZE`, `VACUUM`, `REINDEX`, `REFRESH MATERIALIZED VIEW`,
    `OPTIMIZE TABLE`, `CHECK TABLE`, `REPAIR TABLE`), native dump/restore (`pg_dump`/`pg_restore`,
    `mysqldump`/`mysql`, `mongodump`/`mongorestore`), and read-only administration views for
    PostgreSQL, MySQL, and MongoDB.
- **Customization & Theming:**
  - Dedicated `View` popover controls (panel switches, workspace/editor zoom, System/Light/Dark
    selector) and `Settings` workspace panel with shortcut rebinding.
  - Custom theme system (`src/ui/theme/`) supporting live `org.freedesktop.portal.Settings`
    color-scheme tracking, auto-discovered paired GtkSourceView style scheme presets, a live
    **Settings → Appearance** theme builder (Light & Dark or Single variant, contrast warnings,
    duplicate/import/export `.toml` files in `$XDG_CONFIG_HOME/mind/themes/`), and theme-aware
    styling across GTK widgets, dropdowns, and the ERD canvas.
