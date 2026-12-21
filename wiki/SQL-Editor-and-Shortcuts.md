# SQL Editor and Shortcuts

## Editor Capabilities

- **Dialect-aware parsing:** Automatically adapts lexing, formatting, completion, and error
  reporting when switching between SQLite, PostgreSQL, and MySQL connections.
- **MongoDB MQL editor:** MongoDB connections use a dedicated MQL lexer/formatter with collection
  completion and syntax diagnostics.
- **Statement execution:** Execute the statement at your cursor (`Ctrl+Return`) or execute all
  statements in a script sequentially (`Ctrl+Shift+Return`).
- **Bind parameters (SQL only):** SQL queries (SQLite, PostgreSQL, MySQL) with `:name`, `@name`,
  `?1`, `$1`, or `?` placeholders prompt cleanly for bound values before execution. MongoDB MQL
  does not support bind parameters.
- **Formatting & diagnostics:** Format SQL (`Ctrl+Shift+F`), inspect local syntax warnings and
  backend diagnostics (`EXPLAIN` / savepoints), autocomplete tables/columns/aliases/types, and jump
  to definitions (`F12`).
- **Transactions:** Use **Begin**, **Commit**, and **Rollback** controls in the status/toolbar area;
  Mind warns if you try to disconnect or switch databases with an open transaction.

---

## Default Keyboard Shortcuts

All shortcuts can be inspected anytime via **Help → Shortcuts** (`Ctrl+/`) and customized in
**Settings → Shortcuts** (with automatic duplicate detection).

| Category | Action | Default Shortcut |
| --- | --- | --- |
| File & Connections | Open | `Ctrl+O` |
| File & Connections | Connect | `Ctrl+K` |
| File & Connections | Disconnect | `Ctrl+W` |
| File & Connections | Quit | `Ctrl+Q` |
| Query & Editor | New Query Tab | `Ctrl+T` |
| Query & Editor | Close Query Tab | `Ctrl+Shift+W` |
| Query & Editor | Execute Query | `Ctrl+Return` |
| Query & Editor | Execute All Queries | `Ctrl+Shift+Return` |
| Query & Editor | Explain Query | `Ctrl+Shift+E` |
| Query & Editor | Format SQL | `Ctrl+Shift+F` |
| Query & Editor | Find | `Ctrl+F` |
| Query & Editor | Find and Replace | `Ctrl+Shift+H` |
| Query & Editor | Go to Definition | `F12` |
| Query & Editor | Save Query | `Ctrl+S` |
| View & Tools | Toggle Schema Browser | *(unbound)* |
| View & Tools | Toggle Results Panel | *(unbound)* |
| View & Tools | Toggle Editor Toolbar | `Ctrl+Shift+B` |
| View & Tools | Schema Diagram (ERD) | `Ctrl+Shift+D` |
| View & Tools | Query History | `Ctrl+H` |
| View & Tools | Settings / Preferences | `Ctrl+,` |
| View & Tools | Keyboard Shortcuts | `Ctrl+/` |
