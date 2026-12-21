use crate::db::backend::{ConnectionConfig, sanitize_uri_credentials};
use crate::db::error::{DbError, DbResult};
use mongodb::bson::Document;
use mongodb::options::{AuthMechanism, ClientOptions, ReadPreference, SelectionCriteria};
use mongodb::{ClientSession, Cursor, SessionCursor};
use std::time::Duration;

pub(super) async fn collect_cursor(mut cursor: Cursor<Document>) -> DbResult<Vec<Document>> {
    let mut docs = Vec::new();
    while cursor
        .advance()
        .await
        .map_err(|e| map_mongo_err("cursor advance", e))?
    {
        docs.push(
            cursor
                .deserialize_current()
                .map_err(|e| map_mongo_err("cursor deserialize", e))?,
        );
    }
    Ok(docs)
}

pub(super) async fn collect_session_cursor(
    mut cursor: SessionCursor<Document>,
    sess: &mut ClientSession,
) -> DbResult<Vec<Document>> {
    let mut docs = Vec::new();
    while cursor
        .advance(sess)
        .await
        .map_err(|e| map_mongo_err("cursor advance", e))?
    {
        docs.push(
            cursor
                .deserialize_current()
                .map_err(|e| map_mongo_err("cursor deserialize", e))?,
        );
    }
    Ok(docs)
}

pub(super) fn map_mongo_err(op: &str, err: mongodb::error::Error) -> DbError {
    DbError::SqlInput {
        message: format!("MongoDB {op} failed: {err}"),
        offset: None,
    }
}

pub(super) fn parse_mongo_port(raw: &str) -> DbResult<u16> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(27017);
    }
    match trimmed.parse::<u16>() {
        Ok(port) if port > 0 => Ok(port),
        _ => Err(DbError::InvalidOperation(
            "Invalid MongoDB port; expected a number from 1 to 65535.".into(),
        )),
    }
}

pub(super) fn build_mongo_uri(config: &ConnectionConfig) -> DbResult<String> {
    if let Some(uri) = config.param("uri").map(str::trim).filter(|s| !s.is_empty()) {
        if !uri.starts_with("mongodb://") && !uri.starts_with("mongodb+srv://") {
            return Err(DbError::InvalidOperation(
                "Invalid MongoDB URI: must start with `mongodb://` or `mongodb+srv://`.".into(),
            ));
        }
        return Ok(inject_uri_credentials(
            uri,
            config.param("user"),
            config.param("password"),
        ));
    }

    let host = config
        .param("host")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("localhost");
    let port = parse_mongo_port(config.param("port").unwrap_or("27017"))?;
    let db = config
        .param("database")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let user = config
        .param("user")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let password = config.param("password").unwrap_or("");
    let auth_source = config
        .param("authSource")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let auth = match user {
        Some(u) if !password.is_empty() => format!("{}:{}@", pct_encode(u), pct_encode(password)),
        Some(u) => format!("{}@", pct_encode(u)),
        None => String::new(),
    };
    let db_part = db.unwrap_or("");
    let mut uri = format!("mongodb://{auth}{host}:{port}/{db_part}");
    if let Some(src) = auth_source {
        uri.push_str(&format!("?authSource={}", pct_encode(src)));
    }
    Ok(uri)
}

fn inject_uri_credentials(uri: &str, user: Option<&str>, password: Option<&str>) -> String {
    let Some((scheme, rest)) = uri.split_once("://") else {
        return uri.to_string();
    };
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let tail = &rest[authority_end..];
    let host_part = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let uri_user = authority
        .rsplit_once('@')
        .and_then(|(u, _)| u.split(':').next())
        .filter(|u| !u.is_empty());
    let explicit_user = user
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(pct_encode);
    let effective_user = explicit_user.or_else(|| uri_user.map(str::to_string));
    let effective_pass = password.filter(|p| !p.is_empty());

    match (effective_user, effective_pass) {
        (Some(u), Some(p)) => format!("{scheme}://{u}:{}@{host_part}{tail}", pct_encode(p)),
        _ => uri.to_string(),
    }
}

pub(super) fn apply_driver_options(
    opts: &mut ClientOptions,
    config: &ConnectionConfig,
) -> DbResult<()> {
    if let Some(rs) = config
        .param("replicaSet")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        opts.repl_set_name = Some(rs.to_string());
    }
    if let Some(direct) = config
        .param("directConnection")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let parsed = direct.parse::<bool>().map_err(|_| {
            DbError::InvalidOperation(format!("Invalid directConnection value '{direct}'."))
        })?;
        opts.direct_connection = Some(parsed);
    }
    if let Some(ms) = parse_opt_u64(config.param("connectTimeoutMS"), "connectTimeoutMS")? {
        opts.connect_timeout = Some(Duration::from_millis(ms));
    }
    if let Some(ms) = parse_opt_u64(
        config.param("serverSelectionTimeoutMS"),
        "serverSelectionTimeoutMS",
    )? {
        opts.server_selection_timeout = Some(Duration::from_millis(ms));
    }
    if let Some(max) = parse_opt_u32(config.param("maxPoolSize"), "maxPoolSize")? {
        opts.max_pool_size = Some(max);
    }
    if let Some(min) = parse_opt_u32(config.param("minPoolSize"), "minPoolSize")? {
        opts.min_pool_size = Some(min);
    }
    if let Some(rp) = config
        .param("readPreference")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pref = match rp.to_ascii_lowercase().as_str() {
            "primary" => ReadPreference::Primary,
            "primarypreferred" => ReadPreference::PrimaryPreferred {
                options: Default::default(),
            },
            "secondary" => ReadPreference::Secondary {
                options: Default::default(),
            },
            "secondarypreferred" => ReadPreference::SecondaryPreferred {
                options: Default::default(),
            },
            "nearest" => ReadPreference::Nearest {
                options: Default::default(),
            },
            _ => {
                return Err(DbError::InvalidOperation(format!(
                    "Unsupported MongoDB readPreference '{rp}'."
                )));
            }
        };
        opts.selection_criteria = Some(SelectionCriteria::ReadPreference(pref));
    }
    if let Some(mech) = config
        .param("authMechanism")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(ref mut cred) = opts.credential
    {
        cred.mechanism = Some(match mech.to_ascii_uppercase().as_str() {
            "SCRAM-SHA-256" => AuthMechanism::ScramSha256,
            "SCRAM-SHA-1" => AuthMechanism::ScramSha1,
            "MONGODB-X509" => AuthMechanism::MongoDbX509,
            "PLAIN" => AuthMechanism::Plain,
            other => {
                return Err(DbError::InvalidOperation(format!(
                    "Unsupported MongoDB authMechanism '{other}'."
                )));
            }
        });
    }
    Ok(())
}

pub(super) fn safe_uri_error(uri: &str, err: impl std::fmt::Display) -> DbError {
    let clean_uri = sanitize_uri_credentials(uri);
    DbError::InvalidOperation(format!("Invalid MongoDB URI ({clean_uri}): {err}"))
}

fn parse_opt_u64(raw: Option<&str>, name: &str) -> DbResult<Option<u64>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    s.parse::<u64>()
        .map(Some)
        .map_err(|_| DbError::InvalidOperation(format!("Invalid {name}: '{s}'.")))
}

fn parse_opt_u32(raw: Option<&str>, name: &str) -> DbResult<Option<u32>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    s.parse::<u32>()
        .map(Some)
        .map_err(|_| DbError::InvalidOperation(format!("Invalid {name}: '{s}'.")))
}

fn pct_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_sanitizes_mongo_uris() {
        assert_eq!(parse_mongo_port("").unwrap(), 27017);
        assert!(parse_mongo_port("0").is_err());

        let cfg = ConnectionConfig::new("mongodb")
            .with_param("host", "db.local")
            .with_param("port", "27018")
            .with_param("database", "app")
            .with_param("user", "alice")
            .with_param("password", "p@ss:1")
            .with_param("authSource", "admin");
        assert_eq!(
            build_mongo_uri(&cfg).unwrap(),
            "mongodb://alice:p%40ss%3A1@db.local:27018/app?authSource=admin"
        );
        assert_eq!(
            sanitize_uri_credentials("mongodb://alice:secret@db.local:27018/app"),
            "mongodb://alice@db.local:27018/app"
        );
        assert!(
            build_mongo_uri(&ConnectionConfig::new("mongodb").with_param("uri", "http://bad"))
                .is_err()
        );
    }
}
