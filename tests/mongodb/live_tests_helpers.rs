use crate::common::test_helpers::{env_flag_enabled, has_tool, pct_decode, unique_test_suffix};
use mind::db::backend::ConnectionConfig;
use mind::db::registry::DriverRegistry;
use testcontainers_modules::mongo::Mongo;
use testcontainers_modules::testcontainers::Container;
use testcontainers_modules::testcontainers::ImageExt;
use testcontainers_modules::testcontainers::runners::SyncRunner;

pub(super) struct MongoCleanupGuard {
    pub(super) config: ConnectionConfig,
    pub(super) collections: Vec<String>,
}

impl Drop for MongoCleanupGuard {
    fn drop(&mut self) {
        if let Ok(backend) = DriverRegistry::with_builtin_drivers().connect(&self.config) {
            for coll in &self.collections {
                let _ = backend.execute_with_params(&format!("db.{coll}.drop()"), &[]);
            }
        }
    }
}

pub(super) fn validate_external_mongo_database(
    db: &str,
    allow_external: bool,
) -> Result<(), String> {
    if !allow_external {
        return Err(
            "External MongoDB testing requires explicit opt-in: set MIND_TEST_ALLOW_EXTERNAL_DB=1 alongside MIND_TEST_MONGODB_URL / MIND_TEST_MONGODB_RS_URL.".into(),
        );
    }
    let normalized = db.trim().to_ascii_lowercase();
    if normalized.is_empty() || matches!(normalized.as_str(), "admin" | "local" | "config" | "test")
    {
        return Err(format!(
            "Refusing to run destructive live tests against system/default MongoDB database '{db}'."
        ));
    }
    if !normalized.contains("test") && !normalized.contains("mind_it") {
        return Err(format!(
            "Refusing to run live tests against non-disposable MongoDB database '{db}'. Database name must contain 'test' or 'mind_it'."
        ));
    }
    Ok(())
}

pub(super) fn validate_external_mongo_uri(
    raw: &str,
    allow_external: bool,
) -> Result<String, String> {
    let stripped = raw
        .strip_prefix("mongodb://")
        .or_else(|| raw.strip_prefix("mongodb+srv://"))
        .ok_or_else(|| {
            "External MongoDB URL must start with mongodb:// or mongodb+srv://".to_string()
        })?;
    let authority_and_rest = if let Some((auth, rest)) = stripped.split_once('@') {
        let (raw_user, raw_pw) = auth.split_once(':').unwrap_or((auth, ""));
        let _ = pct_decode(raw_user)?;
        let _ = pct_decode(raw_pw)?;
        rest
    } else {
        stripped
    };
    let (hosts, db_and_query) = authority_and_rest.split_once('/').ok_or_else(|| {
        "External MongoDB URL must specify a disposable database name".to_string()
    })?;
    if hosts.trim().is_empty() {
        return Err("External MongoDB URL must include at least one host".to_string());
    }
    let (raw_db, _query) = db_and_query.split_once('?').unwrap_or((db_and_query, ""));
    let db = pct_decode(raw_db)?;
    validate_external_mongo_database(&db, allow_external)?;
    Ok(raw.to_string())
}

pub(super) enum MongoTestTarget {
    External(ConnectionConfig),
    Container {
        _container: Box<Container<Mongo>>,
        config: ConnectionConfig,
    },
}

impl MongoTestTarget {
    pub(super) fn config(&self) -> &ConnectionConfig {
        match self {
            Self::External(cfg) => cfg,
            Self::Container { config, .. } => config,
        }
    }
}

pub(super) fn check_mongo_backup_tools_with(
    require_tools: bool,
    has_mongodump: bool,
    has_mongorestore: bool,
) -> Result<bool, String> {
    let mut missing = Vec::new();
    if !has_mongodump {
        missing.push("mongodump");
    }
    if !has_mongorestore {
        missing.push("mongorestore");
    }
    if missing.is_empty() {
        return Ok(true);
    }
    let joined = missing.join(" and ");
    if require_tools {
        Err(format!(
            "Missing required MongoDB Database Tools ({joined}) when MIND_TEST_REQUIRE_BACKUP_TOOLS=1"
        ))
    } else {
        Ok(false)
    }
}

pub(super) fn should_run_mongo_backup_restore() -> bool {
    let require_tools = env_flag_enabled("MIND_TEST_REQUIRE_BACKUP_TOOLS");
    match check_mongo_backup_tools_with(
        require_tools,
        has_tool("mongodump"),
        has_tool("mongorestore"),
    ) {
        Ok(true) => true,
        Ok(false) => {
            eprintln!(
                "SKIPPED MongoDB backup/restore round-trip: mongodump/mongorestore not in PATH"
            );
            false
        }
        Err(err) => panic!("{err}"),
    }
}

pub(super) fn start_mongo_test_target() -> Option<MongoTestTarget> {
    if let Ok(uri) = std::env::var("MIND_TEST_MONGODB_URL") {
        let trimmed = uri.trim();
        if !trimmed.is_empty() {
            let allow_external = env_flag_enabled("MIND_TEST_ALLOW_EXTERNAL_DB");
            let validated = validate_external_mongo_uri(trimmed, allow_external)
                .expect("invalid MIND_TEST_MONGODB_URL");
            return Some(MongoTestTarget::External(
                ConnectionConfig::new("mongodb").with_param("uri", validated),
            ));
        }
    }

    if !env_flag_enabled("MIND_TEST_CONTAINERS") {
        return None;
    }

    let container = Mongo::default()
        .with_tag("7")
        .start()
        .expect("start MongoDB 7 testcontainer (ensure Docker or Podman socket is running)");
    let host = container
        .get_host()
        .expect("get MongoDB container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(27017)
        .expect("get MongoDB container mapped port");
    let uri = format!(
        "mongodb://{host}:{port}/mind_it_db_{}?tls=false&directConnection=true",
        unique_test_suffix()
    );
    let config = ConnectionConfig::new("mongodb").with_param("uri", uri);
    Some(MongoTestTarget::Container {
        _container: Box::new(container),
        config,
    })
}
