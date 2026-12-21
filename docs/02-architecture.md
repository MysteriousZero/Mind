# System Architecture

Mind separates GTK4 UI components, application actions/state, pure-Rust SQL/ERD services, and
database drivers behind the object-safe `DatabaseBackend` contract.

```mermaid
flowchart TD
  subgraph UI["src/ui — GTK4 Interface"]
    Window["layout/main_window & workspace"]
    Panels["panels/ — Editor, Schema Browser, Results, Settings"]
    Components["components/ — Menus, ERD Canvas, Completion, Results Grid"]
    Dialogs["dialogs/ — Connect, Open, Backup, CSV, Bind Params"]
  end

  subgraph App["src/app — Actions & State"]
    Actions["actions/ — Query, Browse, Transaction, Maintenance, View"]
    Prefs["preferences.rs & shortcuts.rs"]
    State["state.rs — AppState, ThemeManager, Stores"]
  end

  subgraph Services["src/services — Pure Logic & Workers"]
    Sql["sql/ — Dialect Lexer, Formatter, Diagnostics, Completion, Scope"]
    Mql["mql/ — MQL Diagnostics, Formatting & Completion"]
    Erd["erd/ — Graph Model & Sugiyama-style Layout"]
    Worker["query_service/worker.rs — DbSession Worker Thread"]
  end

  subgraph Db["src/db — Backend Abstraction & Drivers"]
    Backend["backend.rs & registry.rs — DatabaseBackend + DriverRegistry"]
    Sqlite["sqlite/ — rusqlite Backend, Backup, Diagnostics"]
    Postgres["postgres/ — postgres + rustls TLS, Schema, Admin"]
    Mysql["mysql/ — mysql + rustls TLS, Schema, Admin"]
    Mongo["mongodb/ — mongodb + rustls, MQL, BSON, Backup"]
    Stores["Local Stores — connections, history, editor_session, keyring"]
  end

  UI --> App
  Actions --> Services
  Actions --> Db
  Worker --> Backend
  Backend --> Sqlite
  Backend --> Postgres
  Backend --> Mysql
  Backend --> Mongo
  State --> Stores

  style UI fill:#1e3a8a,stroke:#3b82f6,color:#fff
  style App fill:#312e81,stroke:#6366f1,color:#fff
  style Services fill:#064e3b,stroke:#10b981,color:#fff
  style Db fill:#1f2937,stroke:#f59e0b,color:#fff
```

---

## Layer Responsibilities

1. **`src/ui/`**: Owns GTK4 widgets, custom Adwaita CSS (`styles.rs`), theming (`theme/` —
   `colors.rs`, `schemes.rs`, `mod.rs`), menu popover (`app_menu.rs`, `view_menu.rs`), dialogs,
   workspace tabs, `Settings → Appearance` (`settings_theme.rs`), and the theme-aware ERD Cairo
   renderer. UI widgets communicate upward via callbacks and `gio::SimpleAction`s without directly
   running database drivers.
2. **`src/app/`**: Connects GTK actions (`database.rs`, `query/`, `browse.rs`, `transaction.rs`,
   `maintenance.rs`, `view.rs`) to `AppState`, persists preferences (`settings.ini`), custom themes
   (`themes/*.toml`), and keybindings, and coordinates workspace transitions cleanly.
3. **`src/services/`**: Framework-independent pure Rust logic for SQL lexing/formatting/completion/
   diagnostics/scope resolution, CSV delimiter/type inference, ERD graph construction/layout, and
   the dedicated background query worker thread (`DbSession`).
4. **`src/db/`**:
   - `DatabaseBackend` trait defines driver capabilities (`BackendCapabilities`), schema loading,
     SQL execution/validation/explain, transactions, table browsing/mutations, maintenance, and backup.
   - `DriverRegistry` resolves a `ConnectionConfig` (`driver` + params) to `SqliteBackend`,
     `PostgresBackend`, `MysqlBackend`, or `MongoBackend`.
   - Local SQLite persistence stores (`ConnectionStore`, `HistoryStore`, `EditorSessionStore`) track
     saved connections, history, saved queries, and open tab state inside `$XDG_DATA_HOME/mind/mind.db`.

---

## Worker Thread & Cancellation Model

Long-running database work runs off the GTK main loop inside `DbSession`'s background worker thread
(`src/services/query_service/worker.rs`). Results stream back to the GTK main context via channels
and glib polling/dispatch, while cooperative `CancelToken` handles let the user abort active queries
(`sqlite3_interrupt` for SQLite and PostgreSQL backend cancellation tokens for Postgres) without
freezing the window.
