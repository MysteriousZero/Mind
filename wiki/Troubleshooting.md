# Troubleshooting

## Build fails on Linux (`gtk4` or `sourceview5` pkg-config error)

Ensure both GTK4 and GtkSourceView 5 development headers are installed:

```sh
sudo apt-get install build-essential pkg-config libgtk-4-dev libgtksourceview-5-dev libglib2.0-dev libssl-dev
```

## Passwords are not remembered across restarts

Mind stores passwords in the D-Bus Secret Service (`org.freedesktop.secrets`, provided by
`gnome-keyring`, KWallet Secret Service, or KeePassXC). If no Secret Service daemon is running in
your session, Mind keeps passwords in memory for the current session only.

## TLS / SSL connection errors (PostgreSQL, MySQL, MongoDB)

- **PostgreSQL:** Open **Options (alias, TLS/SSL)** in the `Connect` dialog (or click **Edit** on a
  saved profile). For self-signed or private internal CAs, choose `verify-ca` or `verify-full` and
  select your CA certificate PEM file under **Root CA cert**.
- **MySQL:** **TLS Mode** and **Root CA** are shown directly in the connection form (no Options
  expander). Choose `verify-ca` or `verify-full` and select your CA certificate PEM file when
  verifying server identity.
- **MongoDB:** **TLS Mode** and **Root CA** are shown directly in the connection form (no Options
  expander). MongoDB does not have a `verify-full` option; for a custom CA, choose **Verify CA**
  (`verify-ca`), which validates your custom root CA while retaining hostname verification.
- Use `disable` only on trusted local networks.

## `VACUUM` or `REINDEX CONCURRENTLY` fails

SQLite, PostgreSQL, and MySQL do not allow certain maintenance operations (such as `VACUUM` or
`REINDEX CONCURRENTLY` in PostgreSQL, or `ANALYZE`/`OPTIMIZE`/`CHECK`/`REPAIR` in MySQL) inside
an active transaction block. Commit or roll back the open transaction first before running
maintenance.
