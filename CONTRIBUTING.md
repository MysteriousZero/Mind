# Contributing to Mind

Thank you for helping improve Mind. Keep changes focused, preserve database data safety and
transaction guards, and verify SQLite, PostgreSQL, MySQL, and MongoDB behavior where shared code is touched.

## Before starting

- Read the [engineering context](docs/README.md) and [architecture](docs/02-architecture.md).
- Search [existing issues](https://github.com/MysteriousZero/Mind/issues).
- Discuss large backend trait changes, SQL dialect/parser rules, ERD layout changes, or TLS/keyring
  adjustments before implementing them.
- Use [private vulnerability reporting](SECURITY.md) for security issues.

## Local setup

Install Rust (stable, 2024 edition) plus GTK4 and GtkSourceView 5 system libraries:

```sh
# Debian / Ubuntu
sudo apt-get install build-essential pkg-config libgtk-4-dev libgtksourceview-5-dev libglib2.0-dev libssl-dev
```

Fork and clone the repository, then run:

```sh
cargo run
```

No external services are required for SQLite workflows or the unit test suite. For manual
PostgreSQL, MySQL, or MongoDB verification, run a local instance (with TLS if testing SSL modes).
To run the live PostgreSQL, MySQL, and MongoDB integration suites via Testcontainers (Docker or Podman socket):

```sh
MIND_TEST_CONTAINERS=1 cargo test live_ -- --nocapture
```

Or target existing **disposable** test databases directly with `MIND_TEST_ALLOW_EXTERNAL_DB=1`
alongside `MIND_TEST_POSTGRES_URL`, `MIND_TEST_MYSQL_URL`, `MIND_TEST_MONGODB_URL`, and
`MIND_TEST_MONGODB_RS_URL`. For PostgreSQL and MySQL, external testing is rejected unless
`MIND_TEST_ALLOW_EXTERNAL_DB=1` is set and the target database name contains `test` or `mind_it`
(system/default databases `postgres`, `template0`, `template1`, `mysql`, `sys`, `test`, etc. are
always rejected). Set `MIND_TEST_REQUIRE_BACKUP_TOOLS=1` to fail instead of skipping backup/restore
suites when `pg_dump`/`pg_restore` or `mysqldump`/`mysql` are absent.

## Validate a change

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

When modifying database backends or shared abstractions:

- Verify SQLite, PostgreSQL, MySQL, and MongoDB workflows remain unaffected when touching shared code.
- Keep `VACUUM` / `REINDEX` transaction guards intact.
- Never store passwords in `settings.ini` or `mind.db`.

## Pull requests

- Link the relevant issue and describe the user-visible outcome.
- List the exact `cargo` checks and manual UI/database flows verified.
- Include screenshots for visible GTK4 UI changes.
- Call out changes to local SQLite schemas (`mind.db`), `settings.ini`, `DatabaseBackend`, SQL
  lexers/formatters, TLS configuration, or keyring integration.
- Update the relevant document in [`docs/`](docs/) and keep diffs clean and warning-free.

Contributions are submitted under the [MIT License](LICENSE) and must follow the
[Code of Conduct](CODE_OF_CONDUCT.md).
