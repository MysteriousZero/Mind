# Data Security and Privacy

## Local-First Storage & Zero Telemetry

Mind does not collect telemetry, crash analytics, or remote usage logs. All user workspace state
stays strictly on the local machine, and PostgreSQL, MySQL, and MongoDB passwords are isolated
inside the operating system's D-Bus Secret Service keyring.

```mermaid
flowchart TD
  subgraph Secrets["Sensitive Inputs"]
    Pass["PostgreSQL, MySQL & MongoDB Passwords"]
    Cert["Optional Root CA PEM Paths"]
    QueryData["User SQL / MQL & Result Sets"]
  end

  subgraph Trust["Isolation Boundaries"]
    Keyring["D-Bus Secret Service (org.freedesktop.secrets)"]
    Tls["Network TLS (rustls + native / PEM roots)"]
    Sanitize["URI Credential Sanitization (sanitize_uri_credentials)"]
    TempCfg["MongoDB Tool Config (0600 temp YAML, removed on drop)"]
  end

  subgraph Disk["Local Storage ($XDG_DATA_HOME / $XDG_CONFIG_HOME)"]
    Db["mind.db — Saved Profiles (No Passwords), History, Tabs"]
    Ini["settings.ini & themes/*.toml — UI Preferences, Themes & Shortcuts"]
  end

  Pass -->|Stored when saved| Keyring
  Pass -->|Embedded URI passwords stripped| Sanitize
  Sanitize --> Db
  Cert --> Tls
  Pass -->|Injected in-memory only| TempCfg
  Pass -.->|Stripped by serialize_non_secret_config| Db
  Ini -.->|No credentials| Disk

  style Secrets fill:#7f1d1d,stroke:#ef4444,color:#fff
  style Trust fill:#1e3a8a,stroke:#3b82f6,color:#fff
  style Disk fill:#064e3b,stroke:#10b981,color:#fff
```

---

## Credential & Secret Handling

- **No Plaintext Password Persistence:** `serialize_non_secret_config` in `src/db/connections.rs`
  explicitly filters out the `password` parameter and strips embedded URI passwords via
  `sanitize_uri_credentials` before persisting connection profiles to `mind.db`.
- **OS Keyring Integration:** `src/db/keyring.rs` interacts directly with `org.freedesktop.secrets`
  over D-Bus with a 2-second call timeout. Users can store, inspect/re-prompt on failure, or forget
  saved passwords per profile.
- **Session Fallback:** If no D-Bus Secret Service is available in the desktop session, passwords
  stay strictly in memory for the current session only.

---

## Network Transport Security

### PostgreSQL TLS

`src/db/postgres/tls.rs` configures `rustls` without insecure silent downgrades when verification is
selected:

| Mode | Encryption | Server Cert Check | Hostname Check | Notes |
| --- | --- | --- | --- | --- |
| `prefer` | TLS if supported | Yes when TLS used | Yes when TLS used | Opportunistic TLS |
| `require` | Required | No (unless verified) | No | Encrypts traffic without CA verification |
| `verify-ca` | Required | Yes (System / custom PEM) | No | Validates certificate chain |
| `verify-full` | Required | Yes (System / custom PEM) | Yes | Default mode (strictest verification) |
| `disable` | None | No | No | Displays explicit red unencrypted warning |

### MySQL TLS

`src/db/mysql/tls.rs` maps `MySqlSslMode` to `mysql::SslOpts`:

| Mode | TLS | Certificate Validation | Hostname Validation | Notes |
| --- | --- | --- | --- | --- |
| `disable` | No | No | No | Unencrypted connection |
| `prefer` | Yes, if available | Disabled | Disabled | Default mode; falls back to plaintext if TLS is unavailable |
| `require` | Yes | Disabled | Disabled | Encrypts transport without verifying identity |
| `verify-ca` | Yes | Enabled | Disabled | Validates certificate chain (system or custom PEM Root CA) |
| `verify-full` | Yes | Enabled | Enabled | Validates certificate chain and server hostname |

> [!WARNING]
> In MySQL `prefer` and `require` modes, certificate validation and hostname validation are both **disabled** (`with_danger_accept_invalid_certs(true)` and `with_danger_skip_domain_validation(true)`). They protect against passive eavesdropping when TLS is negotiated, but do **not** prevent active man-in-the-middle (MITM) attacks, and `prefer` can fall back to plaintext. Use `verify-full` (or `verify-ca` when only CA chain validation is intended) for verified connections.

### MongoDB TLS

`src/db/mongodb/tls.rs` configures `mongodb::options::Tls` (`rustls`):

| Mode | TLS | Certificate Validation | Hostname Validation | Notes |
| --- | --- | --- | --- | --- |
| `disable` | No | No | No | Default for loopback (`localhost`, `127.0.0.1`, `::1`) without an explicit URI |
| `require` | Yes | Enabled (system CAs) | Enabled | Default for remote hosts |
| `verify-ca` | Yes | Enabled (custom PEM Root CA) | Enabled | Custom root CA while retaining hostname verification |
| `insecure` | Yes | Disabled | Driver default (`allow_invalid_hostnames` unset) | **Unsafe:** sets `allow_invalid_certificates = true`; testing only |

Explicit TLS parameters supplied in a MongoDB connection URI (`mongodb+srv://`, `tls=`, `ssl=`, `tlsCAFile=`, `tlsAllowInvalidCertificates=`) are preserved and not silently overridden unless `sslmode` is explicitly selected.

---

## Mutation, Maintenance & File Safety

- **Transaction Protection:** Active uncommitted transactions require user confirmation before
  disconnecting, switching connections, or exiting. Operations forbidden inside transaction blocks
  (such as `VACUUM` and `REINDEX CONCURRENTLY`) are guarded cleanly.
- **SQLite File & Backup Safety:** Database backups use `rusqlite::backup` and reject overwriting
  the currently active database file.
- **CSV Import Transactions:** CSV imports parse with strict RFC 4180 handling (`src/services/csv_import/mod.rs`)
  and roll back cleanly inside a transaction if any row violates types or constraints.
