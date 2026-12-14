## Summary

<!-- Explain the user-visible outcome and why this approach was chosen. -->

## Related issue

Closes #

## Validation

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets`
- [ ] `cargo test`
- [ ] Tested relevant SQLite and/or PostgreSQL flows manually

## Data, security, and compatibility

- Local storage (`mind.db` / `settings.ini`) change: <!-- None, or describe migration -->
- Secret / keyring / TLS change: <!-- None, or describe -->
- `DatabaseBackend` or SQL dialect change: <!-- None, or describe -->

## Screenshots

<!-- Add before/after images for visible GTK4 UI changes, otherwise remove this section. -->

## Checklist

- [ ] No compiler warnings (`cargo check` / `cargo test` clean)
- [ ] No passwords, private keys, or real database dumps committed
- [ ] Relevant documentation in `docs/` updated for changed behavior
