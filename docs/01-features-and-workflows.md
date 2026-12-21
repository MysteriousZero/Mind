# Features & Workflows

This document summarizes the currently implemented user-facing capabilities across Mind's desktop
workspace.

---

## Connections & Profiles

- **Connect (`Ctrl+K`):** Opens [`show_connect_dialog`](../src/ui/dialogs/connect_dialog.rs) with a
  Devicon DBMS tab strip:
  - **SQLite:** Browse existing `.db`, `.sqlite`, or `.sqlite3` files, or create a new database.
  - **PostgreSQL:** Connect with Host, Port (`5432`), Database, User, Password, `Save this connection`,
    plus collapsible alias and TLS/SSL (`disable`, `prefer`, `require`, `verify-ca`, `verify-full`,
    optional PEM Root CA) options and `Test Connection`.
  - **MySQL:** Connect with Host, Port (`3306`), optional Database, User, Password, `Save this connection`,
    TLS/SSL (`disable`, `prefer`, `require`, `verify-ca`, `verify-full`, optional PEM Root CA),
    keyring storage, and `Test Connection`.
  - **MongoDB:** Connect via Host/Port (`27017`) or Connection URI (`mongodb://` / `mongodb+srv://`),
    optional Database, User/Auth Source, TLS, and keyring storage.
  - **Upcoming DBMS Tabs:** Muted tabs for **Redis**, **MariaDB**, and
    **SQL Server** displaying `<DBMS> coming soon` tooltips.
- **Open (`Ctrl+O`):** Opens [`show_open_connection_dialog`](../src/ui/dialogs/open_dialog.rs)
  with live search across saved SQLite files, PostgreSQL, MySQL, and MongoDB profiles, showing icon, profile name,
  and directory path or host.
- **Status Bar Connection Switcher:** Displays recent/pinned connections with quick connect,
  profile edit, pin/unpin, remove, and **Disconnect** (`Ctrl+W`).

---

## SQL Workspace

- **Multi-Tab Editor:** GtkSourceView 5 SQL tabs with overflow left/right scroll navigation,
  dirty-tab confirmation on close, and automatic per-connection session recovery via
  `editor_session.rs`.
- **Execution:** Run statement at cursor (`Ctrl+Return`), run all statements sequentially
  (`Ctrl+Shift+Return`), explain query plan (`Ctrl+Shift+E`), cancel long-running queries via
  `CancelToken`, and save named queries (`Ctrl+S`).
- **Bind Parameters:** Supports named (`:name`, `@name`), numbered (`?1`, `$1`), and anonymous (`?`)
  placeholders with inline parameter prompts in [`bind_params_dialog.rs`](../src/ui/dialogs/bind_params_dialog.rs).
- **Transactions:** Dedicated `BEGIN`, `COMMIT`, and `ROLLBACK` toolbar controls with active
  transaction state badges and confirmation prompts before disconnecting or switching databases.

---

## Schema Explorer, ERD, Data Browser & Maintenance

- **Schema Explorer:** Tree hierarchy grouped cleanly per database/schema (SQLite, PostgreSQL, MySQL, and sampled MongoDB collections/indexes):
  - Tables (with columns, primary/foreign key icons, table indexes, and triggers)
  - Views, Materialized Views (PostgreSQL), Foreign Tables (PostgreSQL)
  - Functions, Procedures, Sequences, and Custom Types / Enums / Domains (PostgreSQL)
- **Interactive ERD:** Auto-laid-out Entity-Relationship Diagram tab supporting pan, zoom, node
  dragging (preserving manual coordinates across schema refreshes), and schema filtering.
- **Data Browser & CSV/JSON:** Paginated table inspection with column sorting, search, inline
  editing, row insert/delete, `NULL` support, RFC 4180 CSV import, and CSV/JSON result export.
- **Diagnostics & Maintenance:**
  - **SQLite:** `PRAGMA integrity_check`, `PRAGMA quick_check`, `PRAGMA foreign_key_check`,
    online snapshot backup (`rusqlite::backup`), restore, `ANALYZE`, `VACUUM`, `REINDEX`, and size inspection.
  - **PostgreSQL:** `ANALYZE`, `VACUUM`, `VACUUM (ANALYZE)`, `REINDEX`, `REFRESH MATERIALIZED VIEW`,
    `pg_dump`/`pg_restore` backup & restore, plus a read-only **Administration** suite (database/relation sizes, active queries,
    idle-in-transaction sessions, locks/blocking queries, index usage, unused indexes, and table scans).
  - **MySQL:** `ANALYZE TABLE`, `OPTIMIZE TABLE`, `CHECK TABLE`, `mysqldump`/`mysql`
    backup & restore, plus read-only **Administration** views (`REPAIR TABLE` can be run
    manually in the SQL editor).
  - **MongoDB:** Collection and index management, `mongodump`/`mongorestore` backup & restore,
    plus read-only **Administration** views.

---

## Appearance & Customization

- **Color Modes & Portal Sync:** Switch between **System**, **Light**, and **Dark** modes from the
  header bar, **View** popover, or **Settings → Appearance** (`src/ui/panels/settings_theme/mod.rs`). In **System**
  mode, Mind listens to `org.freedesktop.portal.Settings` (`SettingChanged`) for live desktop
  color-scheme updates.
- **Scheme Presets & Custom Themes:** Pick `Default`, paired GtkSourceView style scheme presets
  (`schemes.rs`), or create custom themes with either **Light & Dark** palettes or a **Single**
  fixed variant. The **Appearance** builder provides live preview, WCAG contrast warnings, resettable
  color variables, and `.toml` theme import/export stored in `$XDG_CONFIG_HOME/mind/themes/`.
- **Workspace & Shortcuts:** Adjust workspace and SQL editor zoom (`70%`–`200%`), toggle panel and
  toolbar visibility, and rebind keyboard shortcuts with duplicate detection in
  **Settings → Shortcuts**.
