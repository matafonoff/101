use std::path::PathBuf;

use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecureTransportMode {
    PlaintextDevOnly,
    TlsServerAuth,
    MutualTls,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeEnvironment {
    Development,
    Test,
    Staging,
    Production,
}

#[derive(Clone, Debug)]
pub struct SecureTransportConfig {
    pub mode: SecureTransportMode,
    pub environment: RuntimeEnvironment,
    pub server_name: Option<String>,
    pub ca_certificate_path: Option<PathBuf>,
    pub client_certificate_path: Option<PathBuf>,
    pub client_private_key_path: Option<PathBuf>,
    pub server_certificate_path: Option<PathBuf>,
    pub server_private_key_path: Option<PathBuf>,
    pub require_client_certificate: bool,
    /// Must be explicitly true to allow plaintext; forbidden in production.
    pub allow_insecure_plaintext: bool,
}

#[derive(Error, Debug)]
pub enum SecurityConfigError {
    #[error("plaintext transport is forbidden in production")]
    PlaintextTransportForbidden,

    #[error("server name is required for TLS")]
    MissingServerName,

    #[error("CA certificate is required for this TLS mode")]
    MissingCaCertificate,

    #[error("client certificate is required for mTLS")]
    MissingClientCertificate,

    #[error("client private key is required for mTLS")]
    MissingClientPrivateKey,

    #[error("server certificate is required for TLS")]
    MissingServerCertificate,

    #[error("server private key is required for TLS")]
    MissingServerPrivateKey,

    #[error("client certificate verification must be enabled for mTLS server mode")]
    ClientCertificateVerificationRequired,
}

impl SecureTransportConfig {
    /// Validate config for a **client** (mobile Tauri layer).
    pub fn validate_client(&self) -> Result<(), SecurityConfigError> {
        if self.environment == RuntimeEnvironment::Production
            && self.mode == SecureTransportMode::PlaintextDevOnly
        {
            return Err(SecurityConfigError::PlaintextTransportForbidden);
        }
        if self.environment == RuntimeEnvironment::Production && self.allow_insecure_plaintext {
            return Err(SecurityConfigError::PlaintextTransportForbidden);
        }
        match &self.mode {
            SecureTransportMode::PlaintextDevOnly => Ok(()),
            SecureTransportMode::TlsServerAuth => {
                if self.server_name.is_none() {
                    return Err(SecurityConfigError::MissingServerName);
                }
                Ok(())
            }
            SecureTransportMode::MutualTls => {
                if self.server_name.is_none() {
                    return Err(SecurityConfigError::MissingServerName);
                }
                if self.ca_certificate_path.is_none() {
                    return Err(SecurityConfigError::MissingCaCertificate);
                }
                if self.client_certificate_path.is_none() {
                    return Err(SecurityConfigError::MissingClientCertificate);
                }
                if self.client_private_key_path.is_none() {
                    return Err(SecurityConfigError::MissingClientPrivateKey);
                }
                Ok(())
            }
        }
    }

    /// Validate config for a **server** (game101-server binary).
    pub fn validate_server(&self) -> Result<(), SecurityConfigError> {
        if self.environment == RuntimeEnvironment::Production
            && self.mode == SecureTransportMode::PlaintextDevOnly
        {
            return Err(SecurityConfigError::PlaintextTransportForbidden);
        }
        if self.environment == RuntimeEnvironment::Production && self.allow_insecure_plaintext {
            return Err(SecurityConfigError::PlaintextTransportForbidden);
        }
        match &self.mode {
            SecureTransportMode::PlaintextDevOnly => Ok(()),
            SecureTransportMode::TlsServerAuth => {
                if self.server_certificate_path.is_none() {
                    return Err(SecurityConfigError::MissingServerCertificate);
                }
                if self.server_private_key_path.is_none() {
                    return Err(SecurityConfigError::MissingServerPrivateKey);
                }
                Ok(())
            }
            SecureTransportMode::MutualTls => {
                if self.server_certificate_path.is_none() {
                    return Err(SecurityConfigError::MissingServerCertificate);
                }
                if self.server_private_key_path.is_none() {
                    return Err(SecurityConfigError::MissingServerPrivateKey);
                }
                if !self.require_client_certificate {
                    return Err(SecurityConfigError::ClientCertificateVerificationRequired);
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev_plaintext() -> SecureTransportConfig {
        SecureTransportConfig {
            mode: SecureTransportMode::PlaintextDevOnly,
            environment: RuntimeEnvironment::Development,
            server_name: None,
            ca_certificate_path: None,
            client_certificate_path: None,
            client_private_key_path: None,
            server_certificate_path: None,
            server_private_key_path: None,
            require_client_certificate: false,
            allow_insecure_plaintext: true,
        }
    }

    #[test]
    fn development_plaintext_allowed() {
        assert!(dev_plaintext().validate_client().is_ok());
        assert!(dev_plaintext().validate_server().is_ok());
    }

    #[test]
    fn production_plaintext_rejected_client() {
        let mut cfg = dev_plaintext();
        cfg.environment = RuntimeEnvironment::Production;
        assert!(matches!(
            cfg.validate_client(),
            Err(SecurityConfigError::PlaintextTransportForbidden)
        ));
    }

    #[test]
    fn production_plaintext_rejected_server() {
        let mut cfg = dev_plaintext();
        cfg.environment = RuntimeEnvironment::Production;
        assert!(matches!(
            cfg.validate_server(),
            Err(SecurityConfigError::PlaintextTransportForbidden)
        ));
    }

    #[test]
    fn tls_server_auth_requires_server_name() {
        let cfg = SecureTransportConfig {
            mode: SecureTransportMode::TlsServerAuth,
            environment: RuntimeEnvironment::Development,
            server_name: None,
            ..dev_plaintext()
        };
        assert!(matches!(
            cfg.validate_client(),
            Err(SecurityConfigError::MissingServerName)
        ));
    }

    #[test]
    fn tls_server_auth_client_ok_with_server_name() {
        let cfg = SecureTransportConfig {
            mode: SecureTransportMode::TlsServerAuth,
            environment: RuntimeEnvironment::Staging,
            server_name: Some("api.game101.test".into()),
            ..dev_plaintext()
        };
        assert!(cfg.validate_client().is_ok());
    }

    #[test]
    fn tls_server_auth_server_requires_cert_and_key() {
        let cfg = SecureTransportConfig {
            mode: SecureTransportMode::TlsServerAuth,
            environment: RuntimeEnvironment::Development,
            server_certificate_path: None,
            server_private_key_path: None,
            ..dev_plaintext()
        };
        assert!(matches!(
            cfg.validate_server(),
            Err(SecurityConfigError::MissingServerCertificate)
        ));
    }

    #[test]
    fn mtls_client_requires_ca_cert_client_cert_key() {
        let cfg = SecureTransportConfig {
            mode: SecureTransportMode::MutualTls,
            environment: RuntimeEnvironment::Development,
            server_name: Some("api.game101.test".into()),
            ca_certificate_path: None,
            client_certificate_path: None,
            client_private_key_path: None,
            ..dev_plaintext()
        };
        assert!(matches!(
            cfg.validate_client(),
            Err(SecurityConfigError::MissingCaCertificate)
        ));
    }

    #[test]
    fn mtls_server_requires_client_cert_verification() {
        let cfg = SecureTransportConfig {
            mode: SecureTransportMode::MutualTls,
            environment: RuntimeEnvironment::Development,
            server_certificate_path: Some("/tmp/s.pem".into()),
            server_private_key_path: Some("/tmp/s.key".into()),
            require_client_certificate: false,
            ..dev_plaintext()
        };
        assert!(matches!(
            cfg.validate_server(),
            Err(SecurityConfigError::ClientCertificateVerificationRequired)
        ));
    }

    #[test]
    fn error_display_does_not_contain_key_paths() {
        let cfg = SecureTransportConfig {
            mode: SecureTransportMode::TlsServerAuth,
            environment: RuntimeEnvironment::Development,
            server_name: None,
            ..dev_plaintext()
        };
        let err = cfg.validate_client().unwrap_err();
        let msg = err.to_string();
        // Must not contain any filesystem path fragments
        assert!(!msg.contains("/tmp"));
        assert!(!msg.contains(".key"));
        assert!(!msg.contains(".pem"));
    }
}
