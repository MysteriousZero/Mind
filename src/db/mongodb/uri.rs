use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use mongodb::Cursor;
use mongodb::bson::Document;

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
        return Ok(uri.to_string());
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
    fn builds_mongo_uri_with_validation_and_encoding() {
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
    }
}
