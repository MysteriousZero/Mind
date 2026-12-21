# Mind Engineering Context

This directory is the canonical, versioned context for developers and AI coding agents. Read the
documents relevant to a change before editing code, and update them when implementation facts,
constraints, or architectural boundaries change. End-user instructions live in the
[Wiki](https://github.com/MysteriousZero/Mind/wiki) (mirrored in [`wiki/`](../wiki/)).

| Document | Purpose |
| --- | --- |
| [Features & Workflows](01-features-and-workflows.md) | Implemented UI flows for SQLite, PostgreSQL, MySQL, and MongoDB |
| [Architecture](02-architecture.md) | Layer boundaries, `DatabaseBackend`, and worker concurrency |
| [Data Security & Privacy](03-data-security-and-privacy.md) | Trust boundaries, OS keyring isolation, and TLS configuration |
| [SQL Tooling & ERD](04-sql-tooling-and-erd.md) | Dialect-aware lexer, formatter, diagnostics, completion, and ERD |
| [Roadmap](05-roadmap.md) | Completed phases and upcoming DBMS engines |
| [MongoDB Guide](06-mongodb-guide.md) | MongoDB TLS, auth, MQL reference, BSON editing, and limitations |

Contributor setup, `cargo` checks, and pull-request rules live in [CONTRIBUTING.md](../CONTRIBUTING.md).
