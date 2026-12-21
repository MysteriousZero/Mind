# MongoDB Guide

This guide covers MongoDB support in **Mind**, including connection security, MQL command syntax, BSON handling, and known limitations.

```mermaid
flowchart LR
  Editor["MQL Editor / Data Browser"] --> Parser["Deterministic MQL Lexer & Parser"]
  Parser -->|"find / aggregate / CRUD"| Session["MongoDatabase (ClientSession if in TX)"]
  Parser -->|"runCommand / adminCommand"| Cursor["Cursor Loop (firstBatch + getMore + killCursors)"]
  Session --> Bson["Canonical Extended JSON BSON Layer"]
  Bson -->|"Preserves _id & nested types"| Grid["Results Grid & JSON Field Editor"]
  Backup["Backup / Restore"] -->|"0600 Temp YAML + TLS flags"| Tools["mongodump / mongorestore"]
```

---

## Supported Database Matrix

| Feature | SQLite | PostgreSQL | MySQL | MongoDB |
| :--- | :---: | :---: | :---: | :---: |
| Query / Command Execution | SQL | SQL | SQL | MQL / JSON |
| Schema & Index Explorer | Enforced | Enforced | Enforced | Inferred (sampled) + Indexes |
| Data Browser & Inline Edit | Yes | Yes | Yes | Yes + JSON Field Editor |
| Transactions | Yes | Yes | Yes | Replica Set / Sharded Only |
| Explain Plan | Yes | Yes | Yes | Yes (`executionStats`) |
| CSV Import | Yes | Yes | Yes | Yes |
| Backup / Restore | Native | External (`pg_dump` / `pg_restore`) | External (`mysqldump` / `mysql`) | External (`mongodump` / `mongorestore`) |
| Query Cancellation | Yes | Yes | Yes | No (`query_cancellation: false`) |
| Go to Definition (`F12`) | Yes | Yes | Yes | Collections & Views (`db.<name>`) |
| Bind Parameters (`?`, `:id`) | Yes | Yes | Yes | No (rejected explicitly) |

---

## Connection, Authentication & TLS

- **Host/Port Mode:** Default port `27017`, optional database (defaults to `test`), optional `user` / `password`, and optional `authSource` (e.g., `admin`).
- **URI Mode:** Supports `mongodb://` and `mongodb+srv://` URIs. Any embedded password in a saved URI is stripped before persisting profiles to SQLite; passwords are stored in the OS keyring (`org.freedesktop.secrets`) when enabled.
- **Driver Options:** `ConnectionConfig` supports `replicaSet`, `authMechanism` (`SCRAM-SHA-256`, `SCRAM-SHA-1`, `MONGODB-X509`, `PLAIN`), `readPreference`, `directConnection`, `connectTimeoutMS`, `serverSelectionTimeoutMS`, `maxPoolSize`, and `minPoolSize`.
- **TLS Modes (`rustls`):**
  - **Default:** `require` for remote hosts; `disable` for loopback hosts (`localhost`, `127.0.0.1`, `::1`) when no explicit URI is supplied.
  - **URI Preservation:** Explicit TLS parameters in a direct URI (`mongodb+srv://`, `tls=`, `ssl=`, `tlsCAFile=`, `tlsAllowInvalidCertificates=`) are preserved and never silently overridden unless `sslmode` is explicitly chosen.
  - **`require`:** Enables TLS using system/Mozilla root CAs and verifies the server hostname.
  - **`verify-ca`:** Configures a custom PEM root CA file while **retaining hostname verification**.
  - **`insecure` (Allow invalid certificates — UNSAFE):** Opt-in only (`allow_invalid_certificates = true`) for local/testing servers; disables certificate verification and displays an explicit warning.
  - **`disable`:** Explicitly disables TLS (`Tls::Disabled`).

---

## Supported MQL Command Syntax

Mind parses a safe, deterministic subset of MQL without executing arbitrary JavaScript:

- `show dbs` / `show databases` / `show collections` / `show tables`
- `db.runCommand({ ... })` / `db.adminCommand({ ... })` / raw `{ ... }` JSON commands
- `db.<collection>.find(filter?, projection?).sort({...}).skip(n).limit(n)` (default limit `200`, max `5000`)
- `db.<collection>.findOne(filter?, projection?)`
- `db.<collection>.countDocuments(filter?)` / `db.<collection>.estimatedDocumentCount()`
- `db.<collection>.distinct("field", filter?)`
- `db.<collection>.aggregate([ ... ])`
- `db.<collection>.insertOne({...})` / `db.<collection>.insertMany([...])`
- `db.<collection>.updateOne(filter, update)` / `db.<collection>.updateMany(filter, update)`
- `db.<collection>.deleteOne(filter)` / `db.<collection>.deleteMany(filter)`
- `db.<collection>.explain("executionStats").find(...)`
- `db.createCollection("name", options?)`, `db.<collection>.drop()`, `db.<collection>.renameCollection("newName")`
- `db.<collection>.createIndex(keys, options?)`, `db.<collection>.dropIndex("name")`
- BSON constructors: `ObjectId("...")`, `ISODate("...")`, `NumberInt(...)`, `NumberLong(...)`, `NumberDecimal("...")`, `Timestamp(t, i)`, `MinKey()`, `MaxKey()`, and `/pattern/flags` regex literals.

---

## Data Browser & Schema Inference

- **Schema Inference:** Samples up to 50 documents per collection to report observed BSON types (including mixed types like `Int32 | String (inferred)` and optional `?` fields). Empty collections report `_id: ObjectId`.
- **Type-Preserving Edits:** Updating a field preserves its existing BSON type (`ObjectId`, `Int32`, `Int64`, `Double`, `Decimal128`, `Boolean`, `DateTime`, `Regex`, `Document`, `Array`) using Canonical Extended JSON for nested values and `_id_extjson` row locators. `_id` is immutable; dotted or `$`-prefixed field names, `Binary`, `Timestamp`, `MinKey`, and `MaxKey` cannot be edited inline.
- **JSON Inspector/Editor:** Right-click any cell in the Results Grid and choose **Inspect / Edit JSON…** to view or edit nested documents and arrays.

---

## Backup, Restore & Known Limitations

- **Backup & Restore:** Uses external `mongodump` and `mongorestore` (`--archive --gzip`). Credentials are passed via an escaped temporary `0600` YAML config file (`--config`, cleaned up on drop even on write failure), effective TLS/CA flags are forwarded to the tools, and restore requires MongoDB-specific confirmation and rejects mismatched/empty archive namespaces.
- **Transactions:** Multi-document transactions (`ClientSession`) enroll supported reads and writes and require a MongoDB replica set or sharded cluster; standalone servers return an explicit error, and non-transactional DDL/admin commands are rejected while a transaction is active.
- **Unsupported Operations:** SQL bind parameters (`?`, `:name`), SQL maintenance (`VACUUM`, `ANALYZE`, `REINDEX`), integrity/FK checks, and per-query cancellation are explicitly unsupported.

---

## Integration Testing

Live end-to-end integration tests across MongoDB (`src/db/mongodb/live_tests.rs`), PostgreSQL (`src/db/postgres/live_tests.rs`), and MySQL (`src/db/mysql/live_tests.rs`) are opt-in so ordinary `cargo test` runs without a container runtime:

- **Testcontainers (Docker or Podman):**
  ```sh
  MIND_TEST_CONTAINERS=1 cargo test live_ -- --nocapture
  ```
  With rootless Podman, ensure `systemctl --user start podman.socket` is active and set `DOCKER_HOST=unix:///run/user/$(id -u)/podman/podman.sock`. Testcontainers starts `mongo:7`, `postgres:16-alpine`, and `mysql:8.1` with dynamically mapped ports and cleans up containers on exit or panic.
- **External Server URLs:** Set `MIND_TEST_MONGODB_URL`, or set `MIND_TEST_ALLOW_EXTERNAL_DB=1` with `MIND_TEST_POSTGRES_URL` / `MIND_TEST_MYSQL_URL` targeting dedicated **disposable** test databases (PostgreSQL/MySQL require the DB name to contain `test` or `mind_it`, and system/default databases are always rejected).
- **MongoDB Replica-Set Transactions:** Covered automatically when `MIND_TEST_CONTAINERS=1` via a single-node `mongo:7` `rs0` container, or set `MIND_TEST_MONGODB_RS_URL` to target an external replica set.
- **Go to Definition (`F12`):** Resolves `db.<collection>` and `db."<collection>"` references against known collections and views in the Schema Explorer; inferred document fields and SQL CTE semantics are not applied.
