# Contributing to Mind

Thank you for helping improve Mind. Keep changes focused, preserve database data safety and
transaction guards, and verify both SQLite and PostgreSQL behavior where shared code is touched.

## Before starting

- Read the [engineering context](docs/README.md) and [architecture](docs/02-architecture.md).
- Search [existing issues](https://github.com/SamsterZero/Mind/issues).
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
PostgreSQL verification, run a local PostgreSQL instance (with TLS if testing SSL modes).

## Validate a change

```sh
cargo fmt --check
cargo clippy --all-targets
cargo test
```

When modifying SQLite or PostgreSQL features:

- Verify SQLite workflows remain unaffected when adding PostgreSQL-specific capabilities.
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
