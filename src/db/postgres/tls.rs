#[path = "tls_verifiers.rs"]
mod verifiers;

use crate::db::backend::ConnectionConfig;
use crate::db::error::{DbError, DbResult};
use postgres::config::SslMode;
use rustls::client::WebPkiServerVerifier;
use rustls::crypto::CryptoProvider;
use rustls::{ClientConfig, RootCertStore};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use tokio_postgres_rustls::MakeRustlsConnect;
use verifiers::{EncryptedOnlyVerifier, VerifyCaCertVerifier};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PgSslMode {
    Disable,
    Prefer,
    Require,
    VerifyCa,
    #[default]
    VerifyFull,
}

impl PgSslMode {
    pub const ALL: [Self; 5] = [
        Self::VerifyFull,
        Self::VerifyCa,
        Self::Require,
        Self::Prefer,
        Self::Disable,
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
            Self::Disable => "Disable (unencrypted)",
            Self::Prefer => "Prefer TLS (fallback if unsupported)",
            Self::Require => "Require TLS (encrypt, skip CA check)",
            Self::VerifyCa => "Verify CA (trust chain)",
            Self::VerifyFull => "Verify Full (CA + hostname)",
        }
    }

    pub fn from_param(value: &str) -> DbResult<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "disable" => Ok(Self::Disable),
            "prefer" => Ok(Self::Prefer),
            "require" => Ok(Self::Require),
            "verify-ca" => Ok(Self::VerifyCa),
            "verify-full" => Ok(Self::VerifyFull),
            other => Err(DbError::InvalidOperation(format!(
                "Unsupported PostgreSQL SSL mode: '{other}'."
            ))),
        }
    }

    pub fn from_config(config: &ConnectionConfig) -> DbResult<Self> {
        match config
            .param("sslmode")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => Self::from_param(raw),
            None => Ok(Self::default()),
        }
    }

    pub fn to_postgres_ssl_mode(self) -> SslMode {
        match self {
            Self::Disable => SslMode::Disable,
            Self::Prefer => SslMode::Prefer,
            Self::Require | Self::VerifyCa | Self::VerifyFull => SslMode::Require,
        }
    }
}

#[derive(Clone)]
pub struct PostgresTlsConfig {
    pub mode: PgSslMode,
    client_config: Option<Arc<ClientConfig>>,
}

fn default_ring_provider() -> Arc<CryptoProvider> {
    // Use the pure-C/asm `ring` provider so builds do not require `cmake` for `aws-lc-sys`.
    #[allow(deprecated)]
    Arc::new(rustls::crypto::ring::default_provider())
}

impl PostgresTlsConfig {
    pub fn from_connection_config(config: &ConnectionConfig) -> DbResult<Self> {
        let mode = PgSslMode::from_config(config)?;
        let ca_path = config
            .param("sslrootcert")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(Path::new);

        if mode == PgSslMode::Disable {
            return Ok(Self {
                mode,
                client_config: None,
            });
        }

        let provider = default_ring_provider();
        let supported = provider.signature_verification_algorithms;
        let builder = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(|err| DbError::InvalidOperation(format!("TLS protocol error: {err}")))?;

        let client_config = match mode {
            PgSslMode::Disable => unreachable!(),
            PgSslMode::VerifyFull | PgSslMode::Prefer => {
                let roots = load_root_cert_store(ca_path)?;
                builder.with_root_certificates(roots).with_no_client_auth()
            }
            PgSslMode::VerifyCa => {
                let roots = load_root_cert_store(ca_path)?;
                let inner = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
                    .build()
                    .map_err(|err| {
                        DbError::InvalidOperation(format!("TLS verifier setup failed: {err}"))
                    })?;
                builder
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(VerifyCaCertVerifier { inner }))
                    .with_no_client_auth()
            }
            PgSslMode::Require => {
                if let Some(path) = ca_path {
                    let roots = load_root_cert_store(Some(path))?;
                    let inner =
                        WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
                            .build()
                            .map_err(|err| {
                                DbError::InvalidOperation(format!(
                                    "TLS verifier setup failed: {err}"
                                ))
                            })?;
                    builder
                        .dangerous()
                        .with_custom_certificate_verifier(Arc::new(VerifyCaCertVerifier { inner }))
                        .with_no_client_auth()
                } else {
                    let verifier = Arc::new(EncryptedOnlyVerifier { supported });
                    builder
                        .dangerous()
                        .with_custom_certificate_verifier(verifier)
                        .with_no_client_auth()
                }
            }
        };

        Ok(Self {
            mode,
            client_config: Some(Arc::new(client_config)),
        })
    }

    pub fn make_connector(&self) -> Option<MakeRustlsConnect> {
        self.client_config
            .as_ref()
            .map(|cfg| MakeRustlsConnect::new(cfg.as_ref().clone()))
    }
}

fn load_root_cert_store(ca_path: Option<&Path>) -> DbResult<RootCertStore> {
    let mut store = RootCertStore::empty();

    if let Some(path) = ca_path {
        let file = File::open(path).map_err(|err| {
            DbError::InvalidOperation(format!(
                "Failed to read Root CA certificate '{}': {err}",
                path.display()
            ))
        })?;
        let mut reader = BufReader::new(file);
        let mut certs = Vec::new();
        for item in rustls_pemfile::certs(&mut reader) {
            let cert = item.map_err(|err| {
                DbError::InvalidOperation(format!(
                    "Invalid PEM certificate in '{}': {err}",
                    path.display()
                ))
            })?;
            certs.push(cert);
        }
        if certs.is_empty() {
            return Err(DbError::InvalidOperation(format!(
                "No X.509 certificates found in Root CA file '{}'.",
                path.display()
            )));
        }
        let (added, _) = store.add_parsable_certificates(certs);
        if added == 0 {
            return Err(DbError::InvalidOperation(format!(
                "Could not load any valid certificates from '{}'.",
                path.display()
            )));
        }
        return Ok(store);
    }

    let native = rustls_native_certs::load_native_certs();
    let (added, _) = store.add_parsable_certificates(native.certs);
    if added == 0 {
        let detail = native
            .errors
            .first()
            .map(|e| e.to_string())
            .unwrap_or_else(|| "no system root certificates found".to_string());
        return Err(DbError::InvalidOperation(format!(
            "Failed to load system TLS root certificates: {detail}"
        )));
    }
    Ok(store)
}

pub fn format_tls_connect_error(mode: PgSslMode, err: &postgres::Error) -> DbError {
    let raw = err.to_string();
    if matches!(
        mode,
        PgSslMode::Require | PgSslMode::VerifyCa | PgSslMode::VerifyFull
    ) && raw.contains("does not support TLS")
    {
        return DbError::InvalidOperation(format!(
            "PostgreSQL server does not support TLS (SSL mode is '{}'). Choose 'Prefer TLS' or 'Disable' only for trusted local servers.",
            mode.as_str()
        ));
    }
    DbError::InvalidOperation(format!("PostgreSQL connection failed: {raw}"))
}

#[cfg(test)]
#[path = "tls_tests.rs"]
mod tests;
