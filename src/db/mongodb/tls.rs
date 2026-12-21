use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use mongodb::options::{Tls, TlsOptions};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MongoTlsMode {
    Disable,
    #[default]
    Require,
    VerifyCa,
    Insecure,
}

impl MongoTlsMode {
    pub const ALL: [Self; 4] = [Self::Disable, Self::Require, Self::VerifyCa, Self::Insecure];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disable => "disable",
            Self::Require => "require",
            Self::VerifyCa => "verify-ca",
            Self::Insecure => "insecure",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Disable => "Disable (local only)",
            Self::Require => "Require TLS (system CAs + hostname)",
            Self::VerifyCa => "Verify CA (custom root CA + hostname)",
            Self::Insecure => "Allow invalid certificates (INSECURE)",
        }
    }

    pub fn parse(raw: &str) -> DbResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "require" | "required" | "true" | "verify-full" => Ok(Self::Require),
            "disable" | "disabled" | "false" => Ok(Self::Disable),
            "verify-ca" | "verify_ca" => Ok(Self::VerifyCa),
            "insecure" | "allow-invalid" => Ok(Self::Insecure),
            other => Err(DbError::InvalidOperation(format!(
                "Unsupported MongoDB TLS mode: '{other}'."
            ))),
        }
    }

    pub fn default_for_config(config: &ConnectionConfig) -> Self {
        let host = config
            .param("host")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("localhost");
        if is_local_mongo_host(host) && config.param("uri").is_none_or(|u| u.trim().is_empty()) {
            Self::Disable
        } else {
            Self::Require
        }
    }

    pub fn from_index(index: u32) -> Self {
        Self::ALL.get(index as usize).copied().unwrap_or_default()
    }

    pub fn to_index(self) -> u32 {
        Self::ALL.iter().position(|&m| m == self).unwrap_or(1) as u32
    }

    pub fn uses_root_cert(self) -> bool {
        matches!(self, Self::VerifyCa)
    }

    pub fn is_insecure(self) -> bool {
        matches!(self, Self::Insecure)
    }
}

pub(super) fn is_local_mongo_host(host: &str) -> bool {
    let normalized = host.trim().trim_start_matches('[').trim_end_matches(']');
    normalized.eq_ignore_ascii_case("localhost") || normalized == "127.0.0.1" || normalized == "::1"
}

pub(super) fn uri_specifies_tls(uri: &str) -> bool {
    let lower = uri.trim().to_ascii_lowercase();
    lower.starts_with("mongodb+srv://")
        || lower.contains("tls=")
        || lower.contains("ssl=")
        || lower.contains("tlscafile=")
        || lower.contains("tlsallowinvalidcertificates=")
}

pub(super) fn build_mongo_tls(config: &ConnectionConfig) -> DbResult<Option<Tls>> {
    let explicit_mode = config
        .param("sslmode")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(MongoTlsMode::parse)
        .transpose()?;

    // Do not silently override TLS options already explicitly supplied in a direct URI.
    if let Some(uri) = config.param("uri").map(str::trim).filter(|s| !s.is_empty())
        && uri_specifies_tls(uri)
        && explicit_mode.is_none()
    {
        return Ok(None);
    }

    let mode = explicit_mode.unwrap_or_else(|| MongoTlsMode::default_for_config(config));
    let root_cert = config
        .param("sslrootcert")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    if mode.uses_root_cert() {
        let path = root_cert.as_ref().ok_or_else(|| {
            DbError::InvalidOperation(
                "MongoDB 'Verify CA' mode requires a root CA certificate path.".into(),
            )
        })?;
        if !path.is_file() {
            return Err(DbError::InvalidOperation(format!(
                "MongoDB root CA certificate not found: {}",
                path.display()
            )));
        }
        fs::metadata(path).map_err(|e| {
            DbError::InvalidOperation(format!(
                "MongoDB root CA certificate is unreadable ({}): {e}",
                path.display()
            ))
        })?;
    } else if let Some(ref path) = root_cert
        && !path.is_file()
    {
        return Err(DbError::InvalidOperation(format!(
            "MongoDB root CA certificate not found: {}",
            path.display()
        )));
    }

    let opts = match mode {
        MongoTlsMode::Disable => return Ok(Some(Tls::Disabled)),
        MongoTlsMode::Require => TlsOptions::default(),
        MongoTlsMode::VerifyCa => {
            let mut o = TlsOptions::default();
            o.ca_file_path = root_cert;
            o
        }
        MongoTlsMode::Insecure => {
            let mut o = TlsOptions::default();
            o.allow_invalid_certificates = Some(true);
            o
        }
    };
    Ok(Some(Tls::Enabled(opts)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_require_for_remote_and_disable_for_local() {
        let local = ConnectionConfig::new("mongodb").with_param("host", "localhost");
        assert_eq!(
            MongoTlsMode::default_for_config(&local),
            MongoTlsMode::Disable
        );

        let remote = ConnectionConfig::new("mongodb").with_param("host", "db.example.com");
        assert_eq!(
            MongoTlsMode::default_for_config(&remote),
            MongoTlsMode::Require
        );
        assert!(build_mongo_tls(&remote).unwrap().is_some());
    }

    #[test]
    fn preserves_explicit_uri_tls_and_validates_ca_paths() {
        let srv = ConnectionConfig::new("mongodb")
            .with_param("uri", "mongodb+srv://cluster.example.com/app?tls=true");
        assert!(build_mongo_tls(&srv).unwrap().is_none());

        let missing_ca = ConnectionConfig::new("mongodb")
            .with_param("host", "db.example.com")
            .with_param("sslmode", "verify-ca");
        assert!(build_mongo_tls(&missing_ca).is_err());

        let bad_ca = missing_ca.with_param("sslrootcert", "/no/such/ca.pem");
        assert!(build_mongo_tls(&bad_ca).is_err());
    }
}
