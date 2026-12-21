use crate::common::test_helpers::{env_flag_enabled, pct_decode};
use mind::db::backend::ConnectionConfig;
use testcontainers_modules::mysql::Mysql;
use testcontainers_modules::testcontainers::runners::SyncRunner;
use testcontainers_modules::testcontainers::{Container, ImageExt};

pub(super) enum MySqlTestTarget {
    External(ConnectionConfig),
    Container {
        _container: Box<Container<Mysql>>,
        config: ConnectionConfig,
    },
}

impl MySqlTestTarget {
    pub(super) fn config(&self) -> &ConnectionConfig {
        match self {
            Self::External(cfg) => cfg,
            Self::Container { config, .. } => config,
        }
    }
}

pub(super) fn validate_external_mysql_database(
    db: &str,
    allow_external: bool,
) -> Result<(), String> {
    if !allow_external {
        return Err(
            "External MySQL testing requires explicit opt-in: set MIND_TEST_ALLOW_EXTERNAL_DB=1 alongside MIND_TEST_MYSQL_URL.".into(),
        );
    }
    let normalized = db.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || matches!(
            normalized.as_str(),
            "mysql" | "sys" | "information_schema" | "performance_schema" | "test"
        )
    {
        return Err(format!(
            "Refusing to run destructive live tests against system/default MySQL database '{db}'."
        ));
    }
    if !normalized.contains("test") && !normalized.contains("mind_it") {
        return Err(format!(
            "Refusing to run live tests against non-disposable MySQL database '{db}'. Database name must contain 'test' or 'mind_it'."
        ));
    }
    Ok(())
}

pub(super) fn parse_mysql_url(raw: &str, allow_external: bool) -> Result<ConnectionConfig, String> {
    let stripped = raw
        .strip_prefix("mysql://")
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must start with mysql://".to_string())?;
    let (auth, rest) = stripped
        .split_once('@')
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must include credentials".to_string())?;
    let (raw_user, raw_password) = auth.split_once(':').unwrap_or((auth, ""));
    let user = pct_decode(raw_user)?;
    let password = pct_decode(raw_password)?;
    let (host_port, db_and_query) = rest
        .split_once('/')
        .ok_or_else(|| "MIND_TEST_MYSQL_URL must specify a disposable database name".to_string())?;
    let (raw_database, query) = db_and_query.split_once('?').unwrap_or((db_and_query, ""));
    let database = pct_decode(raw_database)?;
    validate_external_mysql_database(&database, allow_external)?;
    let (host, port) = host_port.split_once(':').unwrap_or((host_port, "3306"));
    if host.trim().is_empty() {
        return Err("MIND_TEST_MYSQL_URL must include a host".to_string());
    }
    if port.parse::<u16>().is_err() {
        return Err(format!("MIND_TEST_MYSQL_URL has invalid port '{port}'"));
    }

    let mut sslmode = "disable".to_string();
    let mut sslrootcert: Option<String> = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(raw_k)?;
        let val = pct_decode(raw_v)?;
        match key.as_str() {
            "sslmode" | "ssl-mode" if !val.is_empty() => sslmode = val,
            "sslrootcert" | "sslca" if !val.is_empty() => sslrootcert = Some(val),
            _ => {}
        }
    }

    let mut cfg = ConnectionConfig::new("mysql")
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

pub(super) fn start_mysql_test_target() -> Option<MySqlTestTarget> {
    if let Ok(raw) = std::env::var("MIND_TEST_MYSQL_URL") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let allow_external = env_flag_enabled("MIND_TEST_ALLOW_EXTERNAL_DB");
            let cfg =
                parse_mysql_url(trimmed, allow_external).expect("invalid MIND_TEST_MYSQL_URL");
            return Some(MySqlTestTarget::External(cfg));
        }
    }

    if !env_flag_enabled("MIND_TEST_CONTAINERS") {
        return None;
    }

    let container = Mysql::default()
        .with_tag("8.1")
        .start()
        .expect("start MySQL 8.1 testcontainer (ensure Docker or Podman socket is running)");
    let host = container
        .get_host()
        .expect("get MySQL container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(3306)
        .expect("get MySQL container mapped port");

    let config = ConnectionConfig::new("mysql")
        .with_param("host", host)
        .with_param("port", port.to_string())
        .with_param("database", "test")
        .with_param("user", "root")
        .with_param("sslmode", "disable");

    Some(MySqlTestTarget::Container {
        _container: Box::new(container),
        config,
    })
}
