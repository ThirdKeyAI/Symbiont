use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};

/// Configuration for the Slack approval channel.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SlackApprovalConfig {
    /// Whether Slack approval is enabled.
    pub enabled: bool,
    /// Slack Bot OAuth token (xoxb-...).
    pub bot_token: Option<String>,
    /// Slack signing secret for verifying webhook callbacks.
    pub signing_secret: Option<String>,
    /// Default Slack channel ID to post approval requests to.
    pub channel_id: Option<String>,
    /// Port for the Slack callback HTTP server.
    pub callback_port: Option<u16>,
    /// Address the Slack callback HTTP server binds to. Defaults to
    /// `127.0.0.1`; put a TLS-terminating reverse proxy in front of it, or set
    /// this explicitly to expose the port.
    #[serde(default)]
    pub callback_bind: Option<IpAddr>,
    /// Slack user ids (`U...`) allowed to approve or deny requests. Anyone
    /// else who can see the message is refused. An empty list denies
    /// everyone, so resolving an enabled config with no approvers is an error.
    #[serde(default)]
    pub approver_user_ids: Vec<String>,
}

/// Resolved Slack configuration with all required fields present.
#[derive(Debug, Clone)]
pub struct ResolvedSlackConfig {
    pub bot_token: String,
    pub signing_secret: String,
    pub channel_id: String,
    pub callback_port: u16,
    pub callback_bind: IpAddr,
    pub approver_user_ids: Vec<String>,
}

/// Errors during configuration resolution.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("Slack approval enabled but `{field}` is not set")]
    MissingField { field: &'static str },
    #[error("Slack approval enabled but `{field}` is empty")]
    EmptyField { field: &'static str },
    #[error(
        "Slack approval enabled but `approver_user_ids` is empty; \
         list the Slack user ids allowed to approve, or disable Slack approval"
    )]
    NoApprovers,
}

impl SlackApprovalConfig {
    /// Resolve the configuration, ensuring all required fields are present.
    ///
    /// Returns `None` if Slack is not enabled. Returns an error if enabled
    /// but missing required fields.
    pub fn resolve(&self) -> Result<Option<ResolvedSlackConfig>, ConfigError> {
        if !self.enabled {
            return Ok(None);
        }

        let bot_token = self
            .bot_token
            .clone()
            .ok_or(ConfigError::MissingField { field: "bot_token" })?;
        let signing_secret = self
            .signing_secret
            .clone()
            .ok_or(ConfigError::MissingField {
                field: "signing_secret",
            })?;
        let channel_id = self.channel_id.clone().ok_or(ConfigError::MissingField {
            field: "channel_id",
        })?;
        // An empty signing secret still produces a valid HMAC, so every
        // caller who knows that could forge callbacks.
        for (field, value) in [
            ("bot_token", &bot_token),
            ("signing_secret", &signing_secret),
            ("channel_id", &channel_id),
        ] {
            if value.trim().is_empty() {
                return Err(ConfigError::EmptyField { field });
            }
        }
        let approver_user_ids: Vec<String> = self
            .approver_user_ids
            .iter()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect();
        if approver_user_ids.is_empty() {
            return Err(ConfigError::NoApprovers);
        }
        let callback_port = self.callback_port.unwrap_or(3456);
        let callback_bind = self
            .callback_bind
            .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));

        Ok(Some(ResolvedSlackConfig {
            bot_token,
            signing_secret,
            channel_id,
            callback_port,
            callback_bind,
            approver_user_ids,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_returns_none() {
        let cfg = SlackApprovalConfig::default();
        assert!(cfg.resolve().unwrap().is_none());
    }

    #[test]
    fn enabled_missing_token_errors() {
        let cfg = SlackApprovalConfig {
            enabled: true,
            ..Default::default()
        };
        let err = cfg.resolve().unwrap_err();
        assert!(err.to_string().contains("bot_token"));
    }

    #[test]
    fn enabled_fully_specified_resolves() {
        let cfg = SlackApprovalConfig {
            enabled: true,
            bot_token: Some("xoxb-test".into()),
            signing_secret: Some("secret".into()),
            channel_id: Some("C123".into()),
            callback_port: Some(4000),
            callback_bind: None,
            approver_user_ids: vec!["U123".into()],
        };
        let resolved = cfg.resolve().unwrap().unwrap();
        assert_eq!(resolved.bot_token, "xoxb-test");
        assert_eq!(resolved.callback_port, 4000);
    }

    #[test]
    fn default_callback_port() {
        let cfg = SlackApprovalConfig {
            enabled: true,
            bot_token: Some("xoxb-test".into()),
            signing_secret: Some("secret".into()),
            channel_id: Some("C123".into()),
            callback_port: None,
            callback_bind: None,
            approver_user_ids: vec!["U123".into()],
        };
        let resolved = cfg.resolve().unwrap().unwrap();
        assert_eq!(resolved.callback_port, 3456);
    }

    fn full_config() -> SlackApprovalConfig {
        SlackApprovalConfig {
            enabled: true,
            bot_token: Some("xoxb-test".into()),
            signing_secret: Some("secret".into()),
            channel_id: Some("C123".into()),
            callback_port: None,
            callback_bind: None,
            approver_user_ids: vec!["U123".into()],
        }
    }

    #[test]
    fn empty_signing_secret_is_rejected() {
        for secret in ["", "   "] {
            let cfg = SlackApprovalConfig {
                signing_secret: Some(secret.into()),
                ..full_config()
            };
            let err = cfg.resolve().unwrap_err();
            assert!(matches!(
                err,
                ConfigError::EmptyField {
                    field: "signing_secret"
                }
            ));
        }
    }

    #[test]
    fn empty_approver_list_is_a_startup_error() {
        for approvers in [vec![], vec![" ".to_string()]] {
            let cfg = SlackApprovalConfig {
                approver_user_ids: approvers,
                ..full_config()
            };
            let err = cfg.resolve().unwrap_err();
            assert!(matches!(err, ConfigError::NoApprovers));
            assert!(err.to_string().contains("approver_user_ids"));
        }
    }

    #[test]
    fn callback_binds_loopback_unless_configured() {
        let resolved = full_config().resolve().unwrap().unwrap();
        assert_eq!(resolved.callback_bind, IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(resolved.approver_user_ids, vec!["U123".to_string()]);

        let cfg = SlackApprovalConfig {
            callback_bind: Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
            ..full_config()
        };
        let resolved = cfg.resolve().unwrap().unwrap();
        assert_eq!(resolved.callback_bind, IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    }

    #[test]
    fn config_without_new_fields_still_deserializes() {
        let cfg: SlackApprovalConfig = serde_json::from_str(
            r#"{"enabled":false,"bot_token":null,"signing_secret":null,"channel_id":null,"callback_port":null}"#,
        )
        .unwrap();
        assert!(cfg.approver_user_ids.is_empty());
        assert!(cfg.callback_bind.is_none());
    }
}
