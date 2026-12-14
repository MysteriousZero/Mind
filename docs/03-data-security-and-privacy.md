# Data Security and Privacy

## Local-First Storage & Zero Telemetry

Mind does not collect telemetry, crash analytics, or remote usage logs. All user workspace state
stays strictly on the local machine, and PostgreSQL passwords are isolated inside the operating
system's D-Bus Secret Service keyring.

```mermaid
flowchart TD
  subgraph Secrets["Sensitive Inputs"]
    Pass["PostgreSQL Passwords"]
    Cert["Optional Root CA PEM Paths"]
    QueryData["User SQL & Result Sets"]
  end

  subgraph Trust["Isolation Boundaries"]
    Keyring["D-Bus Secret Service (org.freedesktop.secrets)"]
    Tls["PostgreSQL TLS (rustls + native / PEM roots)"]
    Params["Parameterized Queries & Transaction Guards"]
  end

  subgraph Disk["Local Storage ($XDG_DATA_HOME / $XDG_CONFIG_HOME)"]
    Db["mind.db — Saved Profiles (No Passwords), History, Tabs"]
    Ini["settings.ini & themes/*.toml — UI Preferences, Themes & Shortcuts"]
  end

  Pass -->|Stored when saved| Keyring
  Cert --> Tls
  QueryData --> Params
  Pass -.->|Stripped by serialize_non_secret_config| Db
  Ini -.->|No credentials| Disk

  style Secrets fill:#7f1d1d,stroke:#ef4444,color:#fff
  style Trust fill:#1e3a8a,stroke:#3b82f6,color:#fff
  style Disk fill:#064e3b,stroke:#10b981,color:#fff
```

---

## Credential & Secret Handling

- **No Plaintext Password Persistence:** `serialize_non_secret_config` in `src/db/connections.rs`
  explicitly filters out the `password` parameter before persisting connection profiles to `mind.db`.
- **OS Keyring Integration:** `src/db/keyring.rs` interacts directly with `org.freedesktop.secrets`
  over D-Bus with a 2-second call timeout. Users can store, inspect/re-prompt on failure, or forget
  saved passwords per profile.
- **Session Fallback:** If no D-Bus Secret Service is available in the desktop session, passwords
  stay strictly in memory for the current session only.

---

## Network Transport Security (PostgreSQL)

`src/db/postgres/tls.rs` configures `rustls` without insecure silent downgrades when verification is
selected:

| Mode | Encryption | Server Cert Check | Hostname Check | Notes |
| --- | --- | --- | --- | --- |
| `prefer` | TLS if supported | Yes when TLS used | Yes when TLS used | Default mode |
| `require` | Required | No (unless verified) | No | Encrypts traffic without CA verification |
| `verify-ca` | Required | Yes (System / custom PEM) | No | Validates certificate chain |
| `verify-full` | Required | Yes (System / custom PEM) | Yes | Strictest verification mode |
| `disable` | None | No | No | Displays explicit red unencrypted warning |

---

## Mutation, Maintenance & File Safety

- **Transaction Protection:** Active uncommitted transactions require user confirmation before
  disconnecting, switching connections, or exiting. Operations forbidden inside transaction blocks
  (such as `VACUUM` and `REINDEX CONCURRENTLY`) are guarded cleanly.
- **SQLite File & Backup Safety:** Database backups use `rusqlite::backup` and reject overwriting
  the currently active database file.
- **CSV Import Transactions:** CSV imports parse with strict RFC 4180 handling (`src/services/csv_import.rs`)
  and roll back cleanly inside a transaction if any row violates types or constraints.
