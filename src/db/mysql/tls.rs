use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use mysql::SslOpts;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MySqlSslMode {
    Disable,
    #[default]
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

impl MySqlSslMode {
    pub const ALL: [Self; 5] = [
        Self::Disable,
        Self::Prefer,
        Self::Require,
        Self::VerifyCa,
        Self::VerifyFull,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disable => "disable",
            Self::Prefer => "prefer",
            Self::Require => "require",
            Self::VerifyCa => "verify-ca",
            Self::VerifyFull => "verify-full",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Disable => "Disable",
            Self::Prefer => "Prefer TLS (fallback if unsupported)",
            Self::Require => "Require TLS",
            Self::VerifyCa => "Verify CA",
            Self::VerifyFull => "Verify Full",
        }
    }

    pub fn parse(raw: &str) -> DbResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "prefer" => Ok(Self::Prefer),
            "disable" | "disabled" => Ok(Self::Disable),
            "require" | "required" => Ok(Self::Require),
            "verify-ca" | "verify_ca" => Ok(Self::VerifyCa),
            "verify-full" | "verify_full" | "verify-identity" | "verify_identity" => {
                Ok(Self::VerifyFull)
            }
            other => Err(DbError::InvalidOperation(format!(
                "Unsupported MySQL SSL mode: '{other}'."
            ))),
        }
    }

    pub fn from_index(index: u32) -> Self {
        Self::ALL.get(index as usize).copied().unwrap_or_default()
    }

    pub fn to_index(self) -> u32 {
        Self::ALL
            .iter()
            .position(|&mode| mode == self)
            .unwrap_or(1) as u32
    }

    pub fn uses_root_cert(self) -> bool {
        matches!(self, Self::VerifyCa | Self::VerifyFull)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MySqlTlsConfig {
    pub mode: MySqlSslMode,
    pub root_cert_path: Option<PathBuf>,
}

impl MySqlTlsConfig {
    pub fn from_config(config: &ConnectionConfig) -> DbResult<Self> {
        let mode = config
            .param("sslmode")
            .map(MySqlSslMode::parse)
            .transpose()?
            .unwrap_or_default();
        let root_cert_path = config
            .param("sslrootcert")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        if mode.uses_root_cert()
            && let Some(ref path) = root_cert_path
            && !path.is_file()
        {
            return Err(DbError::InvalidOperation(format!(
                "MySQL root CA certificate not found: {}",
                path.display()
            )));
        }
        Ok(Self {
            mode,
            root_cert_path,
        })
    }

    pub fn ssl_opts(&self) -> Option<SslOpts> {
        match self.mode {
            MySqlSslMode::Disable => None,
            MySqlSslMode::Prefer | MySqlSslMode::Require => Some(
                SslOpts::default()
                    .with_danger_accept_invalid_certs(true)
                    .with_danger_skip_domain_validation(true),
            ),
            MySqlSslMode::VerifyCa => {
                let mut opts = SslOpts::default().with_danger_skip_domain_validation(true);
                if let Some(ref path) = self.root_cert_path {
                    opts = opts.with_root_cert_path(Some(path.clone()));
                }
                Some(opts)
            }
            MySqlSslMode::VerifyFull => {
                let mut opts = SslOpts::default();
                if let Some(ref path) = self.root_cert_path {
                    opts = opts.with_root_cert_path(Some(path.clone()));
                }
                Some(opts)
            }
        }
    }
}

pub(super) fn is_tls_unsupported_error(err: &mysql::Error) -> bool {
    let msg = err.to_string().to_ascii_lowercase();
    msg.contains("server does not support ssl")
        || msg.contains("does not support tls")
        || msg.contains("ssl is not supported")
        || msg.contains("tls is not supported")
        || msg.contains("no tls")
}

pub(super) fn format_mysql_connect_error(mode: MySqlSslMode, err: &mysql::Error) -> DbError {
    if mode != MySqlSslMode::Disable && is_tls_unsupported_error(err) {
        return DbError::InvalidOperation(format!(
            "MySQL server does not support TLS (SSL mode is '{}'). Choose 'Prefer TLS' or 'Disable' only for trusted local servers.",
            mode.as_str()
        ));
    }
    DbError::InvalidOperation(format!("MySQL connection failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mysql_ssl_modes_and_builds_opts() {
        assert_eq!(MySqlSslMode::parse("").unwrap(), MySqlSslMode::Prefer);
        assert_eq!(
            MySqlSslMode::parse("disabled").unwrap(),
            MySqlSslMode::Disable
        );
        assert_eq!(
            MySqlSslMode::parse("required").unwrap(),
            MySqlSslMode::Require
        );
        assert_eq!(
            MySqlSslMode::parse("verify_ca").unwrap(),
            MySqlSslMode::VerifyCa
        );
        assert_eq!(
            MySqlSslMode::parse("verify-identity").unwrap(),
            MySqlSslMode::VerifyFull
        );
        assert!(MySqlSslMode::parse("bogus").is_err());

        let disable = MySqlTlsConfig::from_config(
            &ConnectionConfig::new("mysql")
                .with_param("user", "root")
                .with_param("sslmode", "disable"),
        )
        .unwrap();
        assert!(disable.ssl_opts().is_none());

        let require = MySqlTlsConfig::from_config(
            &ConnectionConfig::new("mysql")
                .with_param("user", "root")
                .with_param("sslmode", "require"),
        )
        .unwrap();
        assert!(require.ssl_opts().is_some());

        let missing_ca = MySqlTlsConfig::from_config(
            &ConnectionConfig::new("mysql")
                .with_param("user", "root")
                .with_param("sslmode", "verify-ca")
                .with_param("sslrootcert", "/definitely/missing/ca.pem"),
        );
        assert!(missing_ca.is_err());
    }
}
