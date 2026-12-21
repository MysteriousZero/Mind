# Mind
![Minimal SQL Client](/docs/screenshots/query-editor-transaction.png)

Mind is a lean, local-first desktop database client built with Rust, GTK4, and GtkSourceView 5.
It currently supports **SQLite**, **PostgreSQL**, **MySQL**, and **MongoDB** with zero telemetry, local workspace storage,
OS keyring secret isolation, and explicit TLS verification.

**Quick links:** [User Wiki](https://github.com/MysteriousZero/Mind/wiki) ·
[Architecture](docs/02-architecture.md) ·
[Security & Privacy](docs/03-data-security-and-privacy.md) ·
[MongoDB Guide](docs/06-mongodb-guide.md) ·
[Contributing](CONTRIBUTING.md)

## What it does

- **SQLite, PostgreSQL, MySQL, and MongoDB connections:** Open recent files or saved profiles with instant search
  (`Ctrl+O`), or start a new connection (`Ctrl+K`) via dedicated DBMS tabs with Devicon icons.

![Main workspace](/docs/screenshots/main-workspace.png)

- **Dialect-aware SQL & MQL editor:** Multi-tab editor with session recovery, custom SQLite,
  PostgreSQL, and MySQL lexers (including `$$` dollar quotes, `::` casts, and `BEGIN...END` blocks),
  dedicated MongoDB MQL syntax/completion/diagnostics/formatting, bind parameters, and Go to Definition (`F12`).
- **Schema Explorer & Interactive ERD:** Browse SQLite, PostgreSQL, and MySQL schemas, tables,
  views, indexes, triggers, functions, procedures, sequences, and custom types alongside a
  pan/zoom/drag ERD canvas, plus sampled MongoDB schema inference and index inspection.

![Schema Browser with ERD](/docs/screenshots/schema-browser-erd.png)

- **Data Browser & Mutations:** Inspect tables with pagination, sorting, filtering, inline cell
  editing, row insert/delete, explicit `NULL` handling, and transaction state controls
  (`BEGIN` / `COMMIT` / `ROLLBACK`).
- **Export, Import & Maintenance:** Export results to CSV or JSON, import RFC 4180 CSVs, run
  SQLite online backups, restores, and integrity/foreign-key checks, run PostgreSQL and MySQL
  maintenance (`ANALYZE`, `VACUUM`, `REINDEX`, `REFRESH MATERIALIZED VIEW`, `OPTIMIZE TABLE`,
  `CHECK TABLE`) and dump/restore (`pg_dump`/`pg_restore`, `mysqldump`/`mysql`), manage MongoDB
  collections/indexes and `mongodump`/`mongorestore`, and inspect read-only server statistics.
- **Desktop UX:** Follow System, Light, or Dark Adwaita modes (including live desktop portal
  color-scheme updates), switch between paired GtkSourceView scheme presets or custom `.toml`
  themes via **Settings → Appearance** (with live preview, contrast warnings, and import/export),
  zoom workspace UI and SQL text from the View menu, hide toolbars/panels, and reassign keyboard
  shortcuts with duplicate detection.

## How data and privacy work

Mind runs purely as a local desktop application without telemetry or cloud sync:

- **Application state:** Connection profiles (excluding passwords), query history, saved queries,
  and open workspace tabs are stored locally in `$XDG_DATA_HOME/mind/mind.db` (default
  `~/.local/share/mind/mind.db`).
- **Preferences:** Theme mode, active theme selection, editor settings, zoom level, and custom
  shortcuts are stored in `$XDG_CONFIG_HOME/mind/settings.ini` (default
  `~/.config/mind/settings.ini`), and user-created themes are stored as `.toml` files in
  `$XDG_CONFIG_HOME/mind/themes/` (default `~/.config/mind/themes/`).
- **Secrets:** PostgreSQL, MySQL, and MongoDB passwords (including passwords embedded in
  MongoDB URIs) are never written into config files or `mind.db`. When enabled, they are stored
  exclusively in the system D-Bus Secret Service (`org.freedesktop.secrets`).
- **Transport security:** PostgreSQL, MySQL, and MongoDB connections use `rustls` with configurable
  TLS modes and optional PEM Root CA paths (MongoDB defaults to `Require` on remote hosts and
  `Disable` on loopback).

See [Data Security & Privacy](docs/03-data-security-and-privacy.md) for the full trust model.

## Getting started

Install Rust plus GTK4 and GtkSourceView 5 development libraries (for example on Debian/Ubuntu):

```sh
sudo apt-get install build-essential pkg-config libgtk-4-dev libgtksourceview-5-dev libglib2.0-dev libssl-dev
cargo run
```

For full build and user guides, see the [User Wiki](https://github.com/MysteriousZero/Mind/wiki) and
[CONTRIBUTING.md](CONTRIBUTING.md).

## Documentation

Use the [engineering context](docs/README.md) when working on the codebase or architecture, and
the [GitHub Wiki](https://github.com/MysteriousZero/Mind/wiki) (source pages mirrored in
[`wiki/`](wiki/)) for end-user guides. Setup, lint/test commands, and pull-request rules live in
[CONTRIBUTING.md](CONTRIBUTING.md).

## Contributing and security

Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request. Report vulnerabilities
privately as described in [SECURITY.md](SECURITY.md). Community participation is governed by the
[Code of Conduct](CODE_OF_CONDUCT.md).

## License

Mind is licensed under the [MIT License](LICENSE).
