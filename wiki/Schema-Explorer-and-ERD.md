# Schema Explorer and ERD

## Schema Explorer

The left sidebar organizes objects cleanly by engine:

- **SQLite:** Tables (expanded to columns, primary/foreign keys, per-table indexes, and per-table
  triggers) and Views.
- **PostgreSQL:** Grouped by schema (`public` and user schemas) with Tables, Views, Materialized
  Views, Foreign Tables, Indexes, Triggers, Functions, Procedures, Sequences, and Custom Types
  (Enums, Domains, and Composites).
- **MySQL:** Grouped by database/schema with Tables, Views, Indexes, Triggers, Functions, and
  Procedures.
- **MongoDB:** Collections with sampled schema inference and Index inspection.

Double-clicking a table opens it directly in the **Data Browser**. Right-clicking or using object
actions lets you inspect definitions, rows, or generate SQL snippets.

---

## Interactive ERD (`Ctrl+Shift+D`)

Click the **Schema Diagram** button next to the database name in the Schema Explorer (or press
`Ctrl+Shift+D`) to open the ERD tab:

- **Automatic layout:** Arranges tables along foreign-key dependencies while preserving manual node
  positions when refreshing schemas.
- **Relationships:** Displays single and composite foreign keys, self-referencing tables, multiple
  relations between two tables, and PostgreSQL enum column links.
- **Navigation:** Pan by dragging the canvas, drag table cards to rearrange, zoom in/out/fit, and
  filter by PostgreSQL schema.
