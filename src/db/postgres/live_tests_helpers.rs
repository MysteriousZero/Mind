use crate::db::backend::ConnectionConfig;
use crate::db::registry::DriverRegistry;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::runners::SyncRunner;
use testcontainers_modules::testcontainers::{Container, ImageExt};

static UNIQUE_SEQ: AtomicU64 = AtomicU64::new(1);

pub(super) fn unique_test_suffix() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = UNIQUE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{:x}_{:x}_{:x}", std::process::id(), ts & 0xffff_ffff, seq)
}

pub(super) struct SqlCleanupGuard {
    pub(super) config: ConnectionConfig,
    pub(super) stmts: Vec<String>,
}

impl Drop for SqlCleanupGuard {
    fn drop(&mut self) {
        if let Ok(backend) = DriverRegistry::with_builtin_drivers().connect(&self.config) {
            for stmt in &self.stmts {
                let _ = backend.execute_with_params(stmt, &[]);
            }
        }
    }
}

pub(super) struct TempArtifactGuard(pub(super) PathBuf);

impl Drop for TempArtifactGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(super) enum PostgresTestTarget {
    External(ConnectionConfig),
    Container {
        _container: Box<Container<Postgres>>,
        config: ConnectionConfig,
    },
}

impl PostgresTestTarget {
    pub(super) fn config(&self) -> &ConnectionConfig {
        match self {
            Self::External(cfg) => cfg,
            Self::Container { config, .. } => config,
        }
    }
}

pub(super) fn validate_external_pg_database(db: &str, allow_external: bool) -> Result<(), String> {
    if !allow_external {
        return Err(
            "External PostgreSQL testing requires explicit opt-in: set MIND_TEST_ALLOW_EXTERNAL_DB=1 alongside MIND_TEST_POSTGRES_URL.".into(),
        );
    }
    let normalized = db.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || matches!(
            normalized.as_str(),
            "postgres" | "template0" | "template1" | "rdsadmin"
        )
    {
        return Err(format!(
            "Refusing to run destructive live tests against system/default PostgreSQL database '{db}'."
        ));
    }
    if !normalized.contains("test") && !normalized.contains("mind_it") {
        return Err(format!(
            "Refusing to run live tests against non-disposable PostgreSQL database '{db}'. Database name must contain 'test' or 'mind_it'."
        ));
    }
    Ok(())
}

fn pct_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("incomplete percent-encoding in URL".into());
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_| "invalid percent-encoding in URL".to_string())?;
            let val = u8::from_str_radix(hex, 16)
                .map_err(|_| format!("invalid percent-encoding '%{hex}' in URL"))?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "URL component is not valid UTF-8".into())
}

pub(super) fn parse_postgres_url(
    raw: &str,
    allow_external: bool,
) -> Result<ConnectionConfig, String> {
    let stripped = raw
        .strip_prefix("postgres://")
        .or_else(|| raw.strip_prefix("postgresql://"))
        .ok_or_else(|| {
            "MIND_TEST_POSTGRES_URL must start with postgres:// or postgresql://".to_string()
        })?;
    let (auth, rest) = stripped
        .split_once('@')
        .ok_or_else(|| "MIND_TEST_POSTGRES_URL must include credentials".to_string())?;
    let (raw_user, raw_password) = auth.split_once(':').unwrap_or((auth, ""));
    let user = pct_decode(raw_user)?;
    let password = pct_decode(raw_password)?;
    let (host_port, db_and_query) = rest.split_once('/').ok_or_else(|| {
        "MIND_TEST_POSTGRES_URL must specify a disposable database name".to_string()
    })?;
    let (raw_database, query) = db_and_query.split_once('?').unwrap_or((db_and_query, ""));
    let database = pct_decode(raw_database)?;
    validate_external_pg_database(&database, allow_external)?;
    let (host, port) = host_port.split_once(':').unwrap_or((host_port, "5432"));
    if host.trim().is_empty() {
        return Err("MIND_TEST_POSTGRES_URL must include a host".to_string());
    }
    if port.parse::<u16>().is_err() {
        return Err(format!("MIND_TEST_POSTGRES_URL has invalid port '{port}'"));
    }

    let mut sslmode = "disable".to_string();
    let mut sslrootcert: Option<String> = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(raw_k)?;
        let val = pct_decode(raw_v)?;
        match key.as_str() {
            "sslmode" if !val.is_empty() => sslmode = val,
            "sslrootcert" if !val.is_empty() => sslrootcert = Some(val),
            _ => {}
        }
    }

    let mut cfg = ConnectionConfig::new("postgres")
        .with_param("host", host)
        .with_param("port", port)
        .with_param("database", &database)
        .with_param("user", &user)
        .with_param("sslmode", &sslmode);
    if let Some(ca) = sslrootcert {
        cfg = cfg.with_param("sslrootcert", &ca);
    }
    if !password.is_empty() {
        cfg = cfg.with_param("password", &password);
    }
    Ok(cfg)
}

pub(super) fn start_postgres_test_target() -> Option<PostgresTestTarget> {
    if let Ok(raw) = std::env::var("MIND_TEST_POSTGRES_URL") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let allow_external = std::env::var("MIND_TEST_ALLOW_EXTERNAL_DB")
                .ok()
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let cfg = parse_postgres_url(trimmed, allow_external)
                .expect("invalid MIND_TEST_POSTGRES_URL");
            return Some(PostgresTestTarget::External(cfg));
        }
    }

    let use_containers = std::env::var("MIND_TEST_CONTAINERS")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !use_containers {
        return None;
    }

    let container = Postgres::default()
        .with_tag("18-alpine")
        .start()
        .expect("start PostgreSQL 18 testcontainer (ensure Docker or Podman socket is running)");
    let host = container
        .get_host()
        .expect("get PostgreSQL container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(5432)
        .expect("get PostgreSQL container mapped port");

    let config = ConnectionConfig::new("postgres")
        .with_param("host", host)
        .with_param("port", port.to_string())
        .with_param("database", "postgres")
        .with_param("user", "postgres")
        .with_param("password", "postgres")
        .with_param("sslmode", "disable");

    Some(PostgresTestTarget::Container {
        _container: Box::new(container),
        config,
    })
}

pub(super) fn has_tool(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}
