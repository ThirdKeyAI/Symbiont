//! HashiCorp Vault secrets backend implementation
//!
//! This module provides a Vault-based secrets store that supports multiple authentication
//! methods and interacts with Vault's KV v2 secrets engine.

use super::{BoxedAuditSink, Secret, SecretAuditEvent, SecretError, SecretStore};
use crate::secrets::config::{VaultAuthConfig, VaultConfig};
use async_trait::async_trait;
use std::time::Duration;
use vaultrs::client::{Client, VaultClient, VaultClientSettingsBuilder};
use vaultrs::error::ClientError;
use vaultrs::kv2;
use vaultrs::token;

#[cfg(test)]
#[path = "vault_protocol_tests.rs"]
mod protocol_tests;

/// Vault-based secrets store implementation
pub struct VaultSecretStore {
    client: VaultClient,
    config: VaultConfig,
    agent_id: String,
    audit_sink: Option<BoxedAuditSink>,
}

/// Require TLS for the Vault address. Plaintext `http` would expose the
/// Vault token and every secret on the wire, so it is accepted only for a
/// loopback host (local development).
fn validate_vault_url(raw: &str) -> Result<(), SecretError> {
    let url = url::Url::parse(raw).map_err(|_| SecretError::ConfigurationError {
        message: "Invalid Vault URL".into(),
    })?;
    let loopback = match url.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(addr)) => addr.is_loopback(),
        Some(url::Host::Ipv6(addr)) => addr.is_loopback(),
        None => false,
    };
    match url.scheme() {
        "https" => Ok(()),
        "http" if loopback => Ok(()),
        _ => Err(SecretError::ConfigurationError {
            message: "Vault URL must use https (http is allowed only for a loopback host)".into(),
        }),
    }
}

impl VaultSecretStore {
    /// Create a new VaultSecretStore with the given configuration and agent ID
    pub async fn new(
        config: VaultConfig,
        agent_id: String,
        audit_sink: Option<BoxedAuditSink>,
    ) -> Result<Self, SecretError> {
        let client = Self::create_vault_client(&config).await?;

        Ok(Self {
            client,
            config,
            agent_id,
            audit_sink,
        })
    }

    /// Create and configure a Vault client
    async fn create_vault_client(config: &VaultConfig) -> Result<VaultClient, SecretError> {
        let mut settings_builder = VaultClientSettingsBuilder::default();
        validate_vault_url(&config.url)?;
        settings_builder.address(&config.url);
        // The configured backend owns authentication and TLS. Library defaults
        // otherwise select ambient VAULT_TOKEN and certificate settings.
        settings_builder.token(match &config.auth {
            VaultAuthConfig::Token { token } => token.as_str(),
            _ => "",
        });
        settings_builder.verify(true);
        settings_builder.ca_certs(
            config
                .tls
                .ca_cert
                .iter()
                .map(|path| {
                    path.to_str().map(str::to_owned).ok_or_else(|| {
                        SecretError::ConfigurationError {
                            message: "Vault CA path is not valid UTF-8".into(),
                        }
                    })
                })
                .collect::<Result<Vec<_>, _>>()?,
        );
        let identity = match (&config.tls.client_cert, &config.tls.client_key) {
            (None, None) => None,
            (Some(cert), Some(key)) => {
                let mut pem =
                    zeroize::Zeroizing::new(tokio::fs::read(cert).await.map_err(|_| {
                        SecretError::ConfigurationError {
                            message: "Cannot read configured Vault client certificate".into(),
                        }
                    })?);
                let key = zeroize::Zeroizing::new(tokio::fs::read(key).await.map_err(|_| {
                    SecretError::ConfigurationError {
                        message: "Cannot read configured Vault client key".into(),
                    }
                })?);
                pem.push(b'\n');
                pem.extend_from_slice(&key);
                Some(reqwest::Identity::from_pem(&pem).map_err(|_| {
                    SecretError::ConfigurationError {
                        message: "Invalid configured Vault client identity".into(),
                    }
                })?)
            }
            _ => {
                return Err(SecretError::ConfigurationError {
                    message: "Vault client certificate and key must be configured together".into(),
                })
            }
        };
        settings_builder.identity(identity);

        // Configure namespace if specified
        if let Some(namespace) = &config.namespace {
            settings_builder.namespace(Some(namespace.clone()));
        }

        // TLS verification is always enforced for Vault connections. The
        // `tls.skip_verify` option was removed entirely because (a) MitM on
        // Vault is game-over for every secret in the system and (b) the
        // previous "allowed outside production" carve-out routinely left
        // staging deployments exposed. Operators that need self-signed
        // certificates must configure `tls.ca_cert` to point at the CA
        // bundle; the client will then validate against it.
        if config.tls.skip_verify {
            return Err(SecretError::ConfigurationError {
                message: "vault.tls.skip_verify has been removed and may not be set. \
                          Point vault.tls.ca_cert at your CA bundle to trust a self-signed \
                          Vault certificate, or fix the certificate on the Vault server."
                    .into(),
            });
        }

        // Set timeouts
        let connection_timeout = Duration::from_secs(config.connection.connection_timeout_seconds);
        settings_builder.timeout(Some(connection_timeout));

        let settings = settings_builder
            .build()
            .map_err(|e| SecretError::ConfigurationError {
                message: format!("Failed to build Vault client settings: {}", e),
            })?;

        let client = VaultClient::new(settings).map_err(|e| SecretError::ConnectionError {
            message: format!("Failed to create Vault client: {}", e),
        })?;

        Ok(client)
    }

    /// Authenticate with Vault using the configured authentication method
    pub async fn authenticate(&mut self) -> Result<(), SecretError> {
        let auth_config = self.config.auth.clone();
        match auth_config {
            VaultAuthConfig::Token { token } => {
                self.client.set_token(&token);
                // Verify token by checking our own capabilities
                self.verify_token().await
            }
            VaultAuthConfig::Kubernetes {
                token_path,
                role,
                mount_path,
            } => {
                self.authenticate_kubernetes(&token_path, &role, &mount_path)
                    .await
            }
            VaultAuthConfig::Aws {
                region,
                role,
                mount_path,
            } => self.authenticate_aws(&region, &role, &mount_path).await,
            VaultAuthConfig::AppRole {
                role_id,
                secret_id,
                mount_path,
            } => {
                self.authenticate_approle(&role_id, &secret_id, &mount_path)
                    .await
            }
        }
    }

    /// Verify the current token is valid
    async fn verify_token(&self) -> Result<(), SecretError> {
        match token::lookup_self(&self.client).await {
            Ok(_) => Ok(()),
            Err(e) => Err(self.map_vault_error(e)),
        }
    }

    /// Authenticate using Kubernetes service account token
    async fn authenticate_kubernetes(
        &mut self,
        token_path: &str,
        role: &str,
        mount_path: &str,
    ) -> Result<(), SecretError> {
        // Read the service account token
        let jwt = tokio::fs::read_to_string(token_path).await.map_err(|e| {
            SecretError::AuthenticationFailed {
                message: format!("Failed to read Kubernetes token from {}: {}", token_path, e),
            }
        })?;

        // Authenticate with Vault
        let auth_info = vaultrs::auth::kubernetes::login(&self.client, mount_path, role, &jwt)
            .await
            .map_err(|e| SecretError::AuthenticationFailed {
                message: format!("Kubernetes authentication failed: {}", e),
            })?;

        self.client.set_token(&auth_info.client_token);
        Ok(())
    }

    /// Authenticate using AWS IAM role
    async fn authenticate_aws(
        &mut self,
        _region: &str,
        role: &str,
        _mount_path: &str,
    ) -> Result<(), SecretError> {
        // For AWS authentication, we need to use the AWS SDK to get credentials
        // and create a signed request. This is a simplified implementation.
        // In a production environment, you would use the AWS SDK to properly
        // generate the required authentication data.

        // This would require additional dependencies and AWS credential configuration
        // For now, return an error indicating this needs to be implemented
        Err(SecretError::UnsupportedOperation {
            operation: format!(
                "AWS IAM authentication not yet implemented for role: {}",
                role
            ),
        })
    }

    /// Authenticate using AppRole
    async fn authenticate_approle(
        &mut self,
        role_id: &str,
        secret_id: &str,
        mount_path: &str,
    ) -> Result<(), SecretError> {
        let auth_info = vaultrs::auth::approle::login(&self.client, mount_path, role_id, secret_id)
            .await
            .map_err(|e| SecretError::AuthenticationFailed {
                message: format!("AppRole authentication failed: {}", e),
            })?;

        self.client.set_token(&auth_info.client_token);
        Ok(())
    }

    /// Get the full path for a secret key
    fn get_secret_path(&self, key: &str) -> String {
        format!("agents/{}/secrets/{}", self.agent_id, key)
    }

    /// Get the base path for listing secrets
    fn get_base_path(&self) -> String {
        format!("agents/{}/secrets", self.agent_id)
    }

    /// Retain the KVv2 envelope: `kv2::read` returns only the inner secret data.
    async fn read_secret(
        &self,
        path: &str,
    ) -> Result<vaultrs::api::kv2::responses::ReadSecretResponse, SecretError> {
        let request = vaultrs::api::kv2::requests::ReadSecretRequest::builder()
            .mount(&self.config.mount_path)
            .path(path)
            .build()
            .map_err(|_| SecretError::ConfigurationError {
                message: "Invalid Vault secret request".into(),
            })?;
        vaultrs::api::exec_with_result(&self.client, request)
            .await
            .map_err(|error| self.map_vault_error(error))
    }

    /// Map Vault client errors to SecretError
    fn map_vault_error(&self, error: ClientError) -> SecretError {
        match error {
            ClientError::RestClientError { .. } => SecretError::ConnectionError {
                message: error.to_string(),
            },
            ClientError::APIError { code: 404, .. } => SecretError::NotFound {
                key: "unknown".to_string(), // We don't always have the key context
            },
            ClientError::APIError { code: 403, .. } => SecretError::PermissionDenied {
                key: "unknown".to_string(),
            },
            ClientError::APIError { code: 401, .. } => SecretError::AuthenticationFailed {
                message: "Vault authentication failed".to_string(),
            },
            ClientError::APIError { code: 429, .. } => SecretError::RateLimitExceeded {
                message: "Vault rate limit exceeded".to_string(),
            },
            _ => SecretError::BackendError {
                message: error.to_string(),
            },
        }
    }

    /// Log an audit event if an audit sink is configured.
    /// In strict mode, returns an error if audit logging fails.
    /// In permissive mode, logs a warning and continues.
    async fn log_audit_event(&self, event: SecretAuditEvent) -> Result<(), SecretError> {
        if let Some(audit_sink) = &self.audit_sink {
            if let Err(e) = audit_sink.log_event(event).await {
                match audit_sink.failure_mode() {
                    crate::secrets::auditing::AuditFailureMode::Strict => {
                        return Err(SecretError::AuditFailed {
                            message: format!("Audit logging failed (strict mode): {}", e),
                        });
                    }
                    crate::secrets::auditing::AuditFailureMode::Permissive => {
                        tracing::warn!("Audit logging failed (permissive mode): {}", e);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Reject secret keys that could address anything outside the calling
/// agent's `agents/<agent_id>/secrets/` subtree. The key is interpolated
/// into a Vault path, so a separator or a `..` segment would reach another
/// agent's secrets.
fn validate_secret_key(key: &str) -> Result<(), SecretError> {
    let invalid = key.is_empty()
        || key.contains('/')
        || key.contains('\\')
        || key.contains("..")
        || key.chars().any(char::is_control);
    if invalid {
        return Err(SecretError::InvalidKeyFormat {
            // Never echo control characters into logs or error output.
            key: key.escape_default().to_string(),
        });
    }
    Ok(())
}

#[async_trait]
impl SecretStore for VaultSecretStore {
    /// Retrieve a secret by key from Vault KV v2
    async fn get_secret(&self, key: &str) -> Result<Secret, SecretError> {
        // Intent log — ensures a paper trail even if the process crashes
        // during the Vault call.
        self.log_audit_event(SecretAuditEvent::attempt(
            self.agent_id.clone(),
            "get_secret".to_string(),
            Some(key.to_string()),
        ))
        .await?;

        validate_secret_key(key)?;
        let path = self.get_secret_path(key);

        let result: Result<Secret, SecretError> = async {
            match self.read_secret(&path).await {
                Ok(secret_response) => {
                    // Extract the secret data from the Vault KVv2 response structure
                    let data = &secret_response.data;

                    // Extract the secret value from a well-known key.
                    // We require secrets to use "value" or "content" — no
                    // heuristic fallback to the "first string value" which
                    // is non-deterministic on unordered JSON objects and could
                    // silently return the wrong field.
                    let secret_value = data
                        .get("value")
                        .or_else(|| data.get("content"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .ok_or_else(|| {
                            let available_keys: Vec<&str> = data
                                .as_object()
                                .map(|obj| obj.keys().map(|k| k.as_str()).collect())
                                .unwrap_or_default();
                            SecretError::BackendError {
                                message: format!(
                                    "Secret '{}' has no 'value' or 'content' key. \
                                     Available keys: [{}]. Store secrets with a 'value' key, \
                                     or use get_secret_field() to request a specific key.",
                                    key,
                                    available_keys.join(", ")
                                ),
                            }
                        })?;

                    // Extract metadata from the Vault response
                    let mut metadata = std::collections::HashMap::new();
                    metadata.insert("created_time".into(), secret_response.metadata.created_time);
                    metadata.insert(
                        "version".into(),
                        secret_response.metadata.version.to_string(),
                    );
                    metadata.insert(
                        "destroyed".into(),
                        secret_response.metadata.destroyed.to_string(),
                    );
                    if !secret_response.metadata.deletion_time.is_empty() {
                        metadata.insert(
                            "deletion_time".into(),
                            secret_response.metadata.deletion_time,
                        );
                    }

                    // Parse created_at timestamp if available - convert to string
                    let created_at = metadata.get("created_time").cloned();

                    // Parse version if available - convert to string
                    let version = metadata.get("version").cloned();

                    Ok(Secret {
                        key: key.to_string(),
                        value: secret_value,
                        metadata: Some(metadata),
                        created_at,
                        version,
                    })
                }
                Err(e) => {
                    let mapped_error = e;
                    // Update the key context if it's a NotFound error
                    match mapped_error {
                        SecretError::NotFound { .. } => Err(SecretError::NotFound {
                            key: key.to_string(),
                        }),
                        SecretError::PermissionDenied { .. } => {
                            Err(SecretError::PermissionDenied {
                                key: key.to_string(),
                            })
                        }
                        other => Err(other),
                    }
                }
            }
        }
        .await;

        // Log audit event — in strict mode, audit failure blocks the operation
        let audit_event = match &result {
            Ok(_) => SecretAuditEvent::success(
                self.agent_id.clone(),
                "get_secret".to_string(),
                Some(key.to_string()),
            ),
            Err(e) => SecretAuditEvent::failure(
                self.agent_id.clone(),
                "get_secret".to_string(),
                Some(key.to_string()),
                e.to_string(),
            ),
        };
        self.log_audit_event(audit_event).await?;

        result
    }

    /// List all secret keys under the agent's secrets path
    async fn list_secrets(&self) -> Result<Vec<String>, SecretError> {
        self.log_audit_event(SecretAuditEvent::attempt(
            self.agent_id.clone(),
            "list_secrets".to_string(),
            None,
        ))
        .await?;

        let base_path = self.get_base_path();

        let result: Result<Vec<String>, SecretError> = async {
            match kv2::list(&self.client, &self.config.mount_path, &base_path).await {
                Ok(list_response) => {
                    // list_response is already a Vec<String> of keys
                    Ok(list_response)
                }
                Err(e) => {
                    // If the path doesn't exist (404), return empty list instead of error
                    match self.map_vault_error(e) {
                        SecretError::NotFound { .. } => Ok(vec![]),
                        other => Err(other),
                    }
                }
            }
        }
        .await;

        // Log audit event — in strict mode, audit failure blocks the operation
        let audit_event = match &result {
            Ok(keys) => {
                SecretAuditEvent::success(self.agent_id.clone(), "list_secrets".to_string(), None)
                    .with_metadata(serde_json::json!({
                        "secrets_count": keys.len()
                    }))
            }
            Err(e) => SecretAuditEvent::failure(
                self.agent_id.clone(),
                "list_secrets".to_string(),
                None,
                e.to_string(),
            ),
        };
        self.log_audit_event(audit_event).await?;

        result
    }
}

impl VaultSecretStore {
    /// Retrieve a specific field from a Vault secret by key.
    ///
    /// Use this when the secret contains multiple fields (e.g. `username`,
    /// `password`) and you need to access a specific one rather than the
    /// default `value`/`content` key used by [`get_secret`].
    pub async fn get_secret_field(&self, key: &str, field: &str) -> Result<Secret, SecretError> {
        self.log_audit_event(
            SecretAuditEvent::attempt(
                self.agent_id.clone(),
                "get_secret_field".to_string(),
                Some(key.to_string()),
            )
            .with_metadata(serde_json::json!({ "field": field })),
        )
        .await?;

        validate_secret_key(key)?;
        let path = self.get_secret_path(key);

        let result: Result<Secret, SecretError> = async {
            match self.read_secret(&path).await {
                Ok(secret_response) => {
                    let data = &secret_response.data;

                    let secret_value = data
                        .get(field)
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .ok_or_else(|| {
                            let available_keys: Vec<&str> = data
                                .as_object()
                                .map(|obj| obj.keys().map(|k| k.as_str()).collect())
                                .unwrap_or_default();
                            SecretError::BackendError {
                                message: format!(
                                    "Secret '{}' has no field '{}'. Available keys: [{}]",
                                    key,
                                    field,
                                    available_keys.join(", ")
                                ),
                            }
                        })?;

                    Ok(Secret::new(key.to_string(), secret_value))
                }
                Err(e) => {
                    let mapped = e;
                    match mapped {
                        SecretError::NotFound { .. } => Err(SecretError::NotFound {
                            key: key.to_string(),
                        }),
                        SecretError::PermissionDenied { .. } => {
                            Err(SecretError::PermissionDenied {
                                key: key.to_string(),
                            })
                        }
                        other => Err(other),
                    }
                }
            }
        }
        .await;

        let audit_event = match &result {
            Ok(_) => SecretAuditEvent::success(
                self.agent_id.clone(),
                "get_secret_field".to_string(),
                Some(key.to_string()),
            )
            .with_metadata(serde_json::json!({ "field": field })),
            Err(e) => SecretAuditEvent::failure(
                self.agent_id.clone(),
                "get_secret_field".to_string(),
                Some(key.to_string()),
                e.to_string(),
            )
            .with_metadata(serde_json::json!({ "field": field })),
        };
        self.log_audit_event(audit_event).await?;

        result
    }

    /// List secrets with prefix filtering
    pub async fn list_secrets_with_prefix(&self, prefix: &str) -> Result<Vec<String>, SecretError> {
        let all_keys = self.list_secrets().await?;
        Ok(all_keys
            .into_iter()
            .filter(|key| key.starts_with(prefix))
            .collect())
    }

    /// Get the agent ID for this store
    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::config::{VaultConnectionConfig, VaultTlsConfig};

    fn create_test_config() -> VaultConfig {
        VaultConfig {
            url: "http://localhost:8200".to_string(),
            auth: VaultAuthConfig::Token {
                token: "test-token".to_string(),
            },
            namespace: None,
            mount_path: "secret".to_string(),
            api_version: "v2".to_string(),
            tls: VaultTlsConfig::default(),
            connection: VaultConnectionConfig::default(),
        }
    }

    #[test]
    fn vault_url_requires_https_unless_loopback() {
        for accepted in [
            "https://vault.example.com:8200",
            "http://localhost:8200",
            "http://127.0.0.1:8200",
            "http://127.8.9.10:8200",
            "http://[::1]:8200",
        ] {
            assert!(validate_vault_url(accepted).is_ok(), "{accepted}");
        }
        for rejected in [
            "http://vault.example.com:8200",
            "http://10.0.0.5:8200",
            "http://localhost.example.com:8200",
            "ftp://localhost:8200",
            "not a url",
        ] {
            assert!(validate_vault_url(rejected).is_err(), "{rejected}");
        }
    }

    #[test]
    fn test_secret_path_generation() {
        let _config = create_test_config();
        // We can't easily test the full VaultSecretStore without a real Vault instance
        // but we can test path generation logic
        let agent_id = "test-agent-123";
        let expected_path = format!("agents/{}/secrets/my-key", agent_id);

        // This would normally be done in the VaultSecretStore
        let path = format!("agents/{}/secrets/{}", agent_id, "my-key");
        assert_eq!(path, expected_path);
    }

    #[test]
    fn secret_keys_cannot_leave_the_agent_subtree() {
        for key in ["my-key", "db_password", "api.token", "KEY_1"] {
            assert!(validate_secret_key(key).is_ok(), "{key}");
        }
        for key in [
            "",
            "../other-agent/secrets/db",
            "..",
            "a/b",
            "/absolute",
            "nested/../../x",
            "a..b",
            "back\\slash",
            "new\nline",
            "nul\0byte",
            "escape\u{1b}[0m",
        ] {
            assert!(
                matches!(
                    validate_secret_key(key),
                    Err(SecretError::InvalidKeyFormat { .. })
                ),
                "{key:?}"
            );
        }
    }

    #[test]
    fn test_base_path_generation() {
        let agent_id = "test-agent-123";
        let expected_base = format!("agents/{}/secrets", agent_id);

        let base_path = format!("agents/{}/secrets", agent_id);
        assert_eq!(base_path, expected_base);
    }
}
