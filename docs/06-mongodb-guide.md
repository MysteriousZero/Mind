# MongoDB Guide

This guide covers MongoDB support in **Mind**, including connection security, MQL command syntax, BSON handling, and known limitations.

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
| Backup / Restore | Native | No | No | External (`mongodump` / `mongorestore`) |
| Query Cancellation | Yes | Yes | Yes | No |
| Bind Parameters (`?`, `:id`) | Yes | Yes | Yes | No (rejected explicitly) |

---

## Connection, Authentication & TLS

- **Host/Port Mode:** Default port `27017`, optional database (defaults to `test`), optional `user` / `password`, and optional `authSource` (e.g., `admin`).
- **URI Mode:** Supports `mongodb://` and `mongodb+srv://` URIs. Any embedded password in a saved URI is stripped before persisting profiles to SQLite; passwords are stored in the OS keyring (`org.freedesktop.secrets`) when enabled.
- **Driver Options:** `ConnectionConfig` supports `replicaSet`, `authMechanism` (`SCRAM-SHA-256`, `SCRAM-SHA-1`, `MONGODB-X509`, `PLAIN`), `readPreference`, `directConnection`, `connectTimeoutMS`, `serverSelectionTimeoutMS`, `maxPoolSize`, and `minPoolSize`.
- **TLS Modes (`rustls`):**
  - **Default:** `Disable` for loopback (`localhost`, `127.0.0.1`, `::1`); `Require` for remote hosts. Explicit TLS parameters in a direct URI are preserved unless overridden.
  - **Require TLS:** Uses system/Mozilla root CAs and verifies server hostname.
  - **Verify CA:** Validates the server certificate against a custom PEM root CA file and verifies hostname.
  - **Allow invalid certificates (INSECURE):** Opt-in only for local/testing servers; disables certificate verification.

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
- **Type-Preserving Edits:** Updating a field preserves its existing BSON type (`ObjectId`, `Int32`, `Int64`, `Double`, `Decimal128`, `Boolean`, `DateTime`, `Regex`, `Document`, `Array`). `_id` is immutable; `Binary`, `Timestamp`, `MinKey`, and `MaxKey` cannot be edited inline.
- **JSON Inspector/Editor:** Right-click any cell in the Results Grid and choose **Inspect / Edit JSON…** to view or edit nested documents and arrays.

---

## Backup, Restore & Known Limitations

- **Backup & Restore:** Uses external `mongodump` and `mongorestore` (`--archive --gzip`). Credentials are passed via a temporary `0600` config file (`--config`) rather than CLI arguments. Restore passes `--drop` and requires confirmation.
- **Transactions:** Multi-document transactions (`ClientSession`) require a MongoDB replica set or sharded cluster; standalone servers return an explicit error.
- **Unsupported Operations:** SQL bind parameters (`?`, `:name`), SQL maintenance (`VACUUM`, `ANALYZE`, `REINDEX`), integrity/FK checks, and per-query cancellation are explicitly unsupported.
