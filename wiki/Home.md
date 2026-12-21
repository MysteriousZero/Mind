# Mind Wiki

Mind is a lean, local-first desktop database client built with Rust, GTK4, and GtkSourceView 5.
It currently supports **SQLite**, **PostgreSQL**, **MySQL**, and **MongoDB**, keeping your workspace
tabs, history, and connection metadata locally on disk while storing server passwords only in your
system keyring.

## Start here

- **New user:** [Getting Started](Getting-Started) and [Connections and Security](Connections-and-Security)
- **SQL workflow:** [SQL Editor and Shortcuts](SQL-Editor-and-Shortcuts)
- **Visual schemas:** [Schema Explorer and ERD](Schema-Explorer-and-ERD)
- **Data & ops:** [Data Browser and Maintenance](Data-Browser-and-Maintenance)
- **Having trouble:** [Troubleshooting](Troubleshooting)

## Current status

Mind runs natively on Linux (Wayland and X11) with SQLite, PostgreSQL, MySQL, and MongoDB support.
Additional engines (Redis, MariaDB, and SQL Server) appear as upcoming tabs in the `Connect` dialog
and are planned on the roadmap.

## Canonical documentation

This Wiki is the readable, user-facing edition of Mind's documentation. The versioned engineering
specification in the repository's [`docs/` directory](https://github.com/MysteriousZero/Mind/tree/main/docs)
is canonical and updated via pull requests.
