# Troubleshooting

## Build fails on Linux (`gtk4` or `sourceview5` pkg-config error)

Ensure both GTK4 and GtkSourceView 5 development headers are installed:

```sh
sudo apt-get install build-essential pkg-config libgtk-4-dev libgtksourceview-5-dev libglib2.0-dev libssl-dev
```

## PostgreSQL passwords are not remembered across restarts

Mind stores passwords in the D-Bus Secret Service (`org.freedesktop.secrets`, provided by
`gnome-keyring`, KWallet Secret Service, or KeePassXC). If no Secret Service daemon is running in
your session, Mind keeps passwords in memory for the current session only.

## PostgreSQL TLS / SSL connection errors

- Check **Options (alias, TLS/SSL)** in the `Connect` dialog (or click **Edit** on a saved
  profile).
- For self-signed or private internal CAs, choose `verify-ca` or `verify-full` and select your CA
  certificate PEM file under **Root CA cert**.
- Use `disable` only on trusted local networks.

## `VACUUM` or `REINDEX CONCURRENTLY` fails

SQLite and PostgreSQL do not allow `VACUUM` (or `REINDEX CONCURRENTLY` in PostgreSQL) inside an
active transaction block. Commit or roll back the open transaction first before running
maintenance.
