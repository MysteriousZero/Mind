# Connections and Security

## Connecting to SQLite

1. Open **Connect** (`Ctrl+K`) and select the **SQLite** tab.
2. Click **Browse…** to pick an existing `.db`, `.sqlite`, or `.sqlite3` file, or **Create new…**
   to initialize a new local database file.
3. Click **Connect**.

SQLite databases are opened via Mind's bundled `rusqlite` engine with full local file access and no
network calls.

---

## Connecting to PostgreSQL

1. Open **Connect** (`Ctrl+K`) and select the **PostgreSQL** tab.
2. Enter **Host**, **Port** (`5432` by default), **Database**, **User**, and **Password**.
3. Leave **Save this connection** checked to keep the connection profile in `Open` / the status bar
   switcher (and save the password in your OS keyring if available).
4. Expand **Options (alias, TLS/SSL)** when needed to set a friendly profile name, choose an SSL
   mode (`prefer`, `require`, `verify-ca`, `verify-full`, `disable`), or select a custom Root CA PEM
   certificate.
5. Click **Test Connection** to verify reachability, or **Connect** to open the workspace.

---

## Where credentials and metadata live

- **Passwords:** Stored strictly in the system D-Bus Secret Service keyring
  (`org.freedesktop.secrets`). If no Secret Service is running, passwords remain in memory for the
  active session only.
- **Connection profiles & history:** Stored locally in `$XDG_DATA_HOME/mind/mind.db` with
  passwords stripped.
- **Preferences, themes & shortcuts:** Stored in `$XDG_CONFIG_HOME/mind/settings.ini` and
  `$XDG_CONFIG_HOME/mind/themes/*.toml`.
