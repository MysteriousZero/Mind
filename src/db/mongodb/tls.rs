use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use mongodb::options::{Tls, TlsOptions};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MongoTlsMode {
    #[default]
    Disable,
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
            Self::Disable => "Disable",
            Self::Require => "Require TLS (system CAs)",
            Self::VerifyCa => "Verify CA (custom root CA)",
            Self::Insecure => "Allow invalid certificates",
        }
    }

    pub fn parse(raw: &str) -> DbResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "disable" | "disabled" | "false" => Ok(Self::Disable),
            "require" | "required" | "true" | "verify-full" => Ok(Self::Require),
            "verify-ca" | "verify_ca" => Ok(Self::VerifyCa),
            "insecure" | "allow-invalid" => Ok(Self::Insecure),
            other => Err(DbError::InvalidOperation(format!(
                "Unsupported MongoDB TLS mode: '{other}'."
            ))),
        }
    }

    pub fn from_index(index: u32) -> Self {
        Self::ALL.get(index as usize).copied().unwrap_or_default()
    }

    pub fn to_index(self) -> u32 {
        Self::ALL.iter().position(|&m| m == self).unwrap_or(0) as u32
    }

    pub fn uses_root_cert(self) -> bool {
        matches!(self, Self::VerifyCa)
    }
}

pub(super) fn build_mongo_tls(config: &ConnectionConfig) -> DbResult<Option<Tls>> {
    let mode = config
        .param("sslmode")
        .map(MongoTlsMode::parse)
        .transpose()?
        .unwrap_or_default();
    let root_cert = config
        .param("sslrootcert")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    if mode.uses_root_cert()
        && let Some(ref path) = root_cert
        && !path.is_file()
    {
        return Err(DbError::InvalidOperation(format!(
            "MongoDB root CA certificate not found: {}",
            path.display()
        )));
    }

    let opts = match mode {
        MongoTlsMode::Disable => return Ok(None),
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
    fn parses_mongo_tls_modes_and_validates_ca() {
        assert_eq!(MongoTlsMode::parse("").unwrap(), MongoTlsMode::Disable);
        assert_eq!(
            MongoTlsMode::parse("require").unwrap(),
            MongoTlsMode::Require
        );
        assert_eq!(
            MongoTlsMode::parse("verify_ca").unwrap(),
            MongoTlsMode::VerifyCa
        );
        assert_eq!(
            MongoTlsMode::parse("insecure").unwrap(),
            MongoTlsMode::Insecure
        );
        assert!(MongoTlsMode::parse("invalid").is_err());

        let missing = ConnectionConfig::new("mongodb")
            .with_param("sslmode", "verify-ca")
            .with_param("sslrootcert", "/no/such/ca.pem");
        assert!(build_mongo_tls(&missing).is_err());
    }
}
