# Security Policy

## Supported versions

Mind is under active development. Security fixes are provided on the latest `main` branch and,
once releases are published, the latest release only.

## Report a vulnerability privately

Use [GitHub private vulnerability reporting](https://github.com/MysteriousZero/Mind/security/advisories/new).
Do not open a public issue for suspected SQL/MQL injection in internal queries, credential disclosure
from OS keyring or local storage, TLS verification bypasses, path-traversal during
backups/exports/CSV imports, malicious SQLite file handling, or Rust crate vulnerabilities.

Include the affected commit or version, impact, minimal reproduction steps or sample schema/CSV,
operating system/GTK4 environment, and any suggested mitigation. Do not include live server
credentials, private keys, or sensitive production database dumps.

## Response targets

- Initial acknowledgement: within 7 days
- Triage: within 14 days
- Status update: at least every 14 days while remediation is active

Please allow coordinated remediation before public disclosure.

## Scope notes

- **Intentional SQL execution:** Mind is an interactive database client designed to run SQL
  queries chosen by the user against databases they have access to. User-authored destructive SQL
  without a client bug is outside vulnerability scope.
- **Unencrypted local connections:** Selecting `disable` TLS mode explicitly turns off
  transport encryption and displays a warning in the connection dialog. Certificate and hostname
  verification bugs under `verify-ca`, `verify-full`, or MongoDB `require`/`verify-ca` are in scope.
- **Local storage & keyring:** Connection passwords are saved only in the D-Bus Secret Service
  keyring (`org.freedesktop.secrets`), not in `mind.db` or `settings.ini`. Any bug that writes
  secrets to config files or logs is in scope.
