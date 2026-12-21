# SQL Tooling & Interactive ERD

Mind uses a shared dialect contract (`SqlDialect::Sqlite`, `SqlDialect::PostgreSql`, and `SqlDialect::MySql` in
`src/services/sql/dialect.rs`) so lexing, formatting, diagnostics, completion, parameter extraction,
and navigation stay consistent with the active database engine.

```mermaid
flowchart LR
  Input["SQL Buffer Text"] --> Lexer["Dialect Lexer (sqlite.rs / postgres.rs / mysql.rs)"]
  Lexer --> Format["SQL Formatter"]
  Lexer --> Diag["Local Diagnostics + Server EXPLAIN/Savepoint"]
  Lexer --> Params["Bind Parameter Extractor"]
  Lexer --> Scope["Scope & Alias Resolver"]
  Scope --> Comp["Autocomplete Popup"]
  Scope --> Def["Go to Definition (F12)"]

  Schema["SchemaSnapshot (Backend Introspection)"] --> Comp
  Schema --> Def
  Schema --> ErdModel["ERD Model & Relationship Resolver"]
  ErdModel --> ErdLayout["ERD Graph Layout & Cairo Canvas"]

  style Lexer fill:#1e3a8a,stroke:#3b82f6,color:#fff
  style Schema fill:#064e3b,stroke:#10b981,color:#fff
  style ErdLayout fill:#312e81,stroke:#6366f1,color:#fff
```

---

## Dialect-Aware SQL Engine (`src/services/sql/`)

- **Lexers (`lexer/`):** Handles single-quoted strings, `E'...'` escapes, line (`--`) and nested block
  (`/* ... */`) comments, PostgreSQL dollar-quoted strings (`$$...$$`, `$tag$...$tag$`), `::` type
  casts, `BEGIN ... END` blocks (such as SQLite triggers and `BEGIN ATOMIC`), without splitting
  compound statements mid-block.
- **Formatter (`formatter.rs`):** Formats keywords and clauses cleanly while preserving comments,
  dollar-quoted PL/pgSQL bodies, JSON operators, arrays, and casts verbatim.
- **Diagnostics (`diagnostics.rs`):** Detects local structural errors (unclosed literals, nested
  comments, mismatched parentheses, trailing commas) and combines them with backend prepare/EXPLAIN
  or PostgreSQL savepoint-safe statement validation, surfacing line/column positions.
- **Scope, Completion & Definition (`scope.rs`, `completion.rs`, `definition.rs`, `catalog/`):**
  Resolves CTEs, schema-qualified tables, table aliases, columns, dialect-specific functions/keywords,
  and PostgreSQL custom enums/domains/type aliases from `SchemaSnapshot`.

---

## Schema Explorer & ERD (`src/services/erd/`, `src/ui/components/erd/`)

- **Relationship Resolution (`model.rs`):** Connects single and composite foreign keys, self-referencing
  tables, multiple foreign keys to the same target table, PostgreSQL custom enum relationships, and
  optional schema filtering.
- **Layout & Persistence (`layout.rs`):** Computes topological table placement while preserving
  manually dragged card positions across schema refreshes.
- **Interactive Canvas (`canvas.rs`, `renderer.rs`):** Supports click selection, node dragging, zoom
  in/out/reset, panning, jumping straight to table data or schema definitions, and live Cairo
  palette updates matching the active Light/Dark mode and custom theme colors.
