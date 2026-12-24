use chrono::Utc;
use dashmap::DashMap;
use std::sync::Arc;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::audit::ApprovalAuditLogger;
use crate::blocks;
use crate::config::ResolvedSlackConfig;
use crate::types::{ApprovalDecision, ApprovalRequest, Approver, Outcome};

/// Pending approval state stored while waiting for a Slack callback.
struct PendingApproval {
    request: ApprovalRequest,
    respond: oneshot::Sender<ApprovalDecision>,
    channel_ts: Option<String>,
}

/// Slack approval relay that posts Block Kit messages and handles callbacks.
pub struct SlackApprovalRelay {
    config: ResolvedSlackConfig,
    client: reqwest::Client,
    pending: DashMap<Uuid, PendingApproval>,
    audit: Arc<ApprovalAuditLogger>,
}

impl SlackApprovalRelay {
    /// Create a new Slack approval relay.
    pub fn new(config: ResolvedSlackConfig, audit: Arc<ApprovalAuditLogger>) -> Self {
        Self {
            config,
            // A hung Slack call must not keep a decided request's task alive.
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()
                .unwrap_or_default(),
            pending: DashMap::new(),
            audit,
        }
    }

    /// Post an approval request to Slack and register it as pending.
    ///
    /// The `respond` sender will be used to deliver the decision when a
    /// Slack button callback arrives.
    pub async fn post_request(
        &self,
        req: ApprovalRequest,
        respond: oneshot::Sender<ApprovalDecision>,
    ) -> Result<(), SlackError> {
        let blocks_json = blocks::approval_blocks(&req);
        let request_id = req.request_id;

        let body = serde_json::json!({
            "channel": self.config.channel_id,
            "text": format!("Approval required: {} [{}]", req.tool, req.risk_label),
            "blocks": blocks_json,
        });

        let resp = self
            .client
            .post("https://slack.com/api/chat.postMessage")
            .header("Authorization", format!("Bearer {}", self.config.bot_token))
            .header("Content-Type", "application/json; charset=utf-8")
            .json(&body)
            .send()
            .await
            .map_err(|e| SlackError::Http(e.to_string()))?;

        let resp_json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| SlackError::Http(e.to_string()))?;

        if resp_json["ok"].as_bool() != Some(true) {
            let err = resp_json["error"].as_str().unwrap_or("unknown").to_string();
            return Err(SlackError::Api(err));
        }

        let ts = resp_json["ts"].as_str().unwrap_or_default().to_string();

        // The decision record is what gates approval; this entry is
        // informational, so a failure here is already logged by the logger.
        let _ = self
            .audit
            .log_slack_posted(request_id, &self.config.channel_id, &ts)
            .await;

        self.pending.insert(
            request_id,
            PendingApproval {
                request: req,
                respond,
                channel_ts: Some(ts),
            },
        );

        Ok(())
    }

    /// Why a callback must be refused, or `None` when it may decide the
    /// request it names.
    ///
    /// A valid signature only proves the callback came from Slack. It does
    /// not prove the person who clicked is allowed to approve, or that the
    /// click belongs to the message this relay posted for the request.
    fn callback_rejection(
        &self,
        posted_ts: Option<&str>,
        user_id: &str,
        channel_id: &str,
        message_ts: &str,
    ) -> Option<&'static str> {
        if user_id.is_empty() {
            return Some("callback has no user id");
        }
        if !self
            .config
            .approver_user_ids
            .iter()
            .any(|approver| approver == user_id)
        {
            return Some("user is not an authorized approver");
        }
        if channel_id != self.config.channel_id {
            return Some("callback channel does not match the approval channel");
        }
        match posted_ts {
            Some(ts) if !ts.is_empty() && ts == message_ts => None,
            _ => Some("callback message does not match the posted approval message"),
        }
    }

    /// Handle a Slack interaction callback (button press).
    ///
    /// Returns `true` if the callback decided a pending request. A callback
    /// from someone outside the approver allowlist, without a user, or for a
    /// different channel or message is refused and leaves the request
    /// pending.
    pub async fn handle_callback(
        &self,
        request_id: Uuid,
        action_id: &str,
        user_id: &str,
        channel_id: &str,
        message_ts: &str,
    ) -> bool {
        // Scope the map guard so it is released before any await.
        let rejection = match self.pending.get(&request_id) {
            // Nobody is waiting for this decision any more: the request was
            // decided on another channel or has expired. Recording a second
            // decision would contradict the first, so the click is refused
            // and the entry is left for the dispatcher to finalize.
            Some(entry) if entry.respond.is_closed() => {
                Some("request was already decided on another channel")
            }
            Some(entry) => self.callback_rejection(
                entry.channel_ts.as_deref(),
                user_id,
                channel_id,
                message_ts,
            ),
            None => {
                tracing::warn!("Callback for unknown request {request_id}");
                return false;
            }
        };
        if let Some(reason) = rejection {
            tracing::warn!(%request_id, user_id, channel_id, "Slack approval callback refused: {reason}");
            let _ = self
                .audit
                .log_error(
                    request_id,
                    &format!("slack callback refused ({reason}); user={user_id:?} channel={channel_id:?}"),
                )
                .await;
            return false;
        }

        let entry = match self.pending.remove(&request_id) {
            Some((_, entry)) => entry,
            None => {
                tracing::warn!("Callback for unknown request {request_id}");
                return false;
            }
        };

        let now = Utc::now();

        // Refuse decisions that arrive after the request's TTL. Without this
        // check a late button-press could retroactively approve a lapsed
        // action. The pending entry has already been removed so the decision
        // cannot be applied twice.
        if now > entry.request.expires_at {
            let expired_decision = ApprovalDecision {
                request_id,
                outcome: Outcome::Expired,
                approver: Approver::Slack {
                    user_id: user_id.to_string(),
                    message_ts: message_ts.to_string(),
                },
                reason: Some("decision arrived after expires_at".to_string()),
                decided_at: now,
            };
            let _ = self.audit.log_decision(&expired_decision).await;
            self.finalize_resolution(&entry.request, Outcome::Expired, user_id, &entry.channel_ts)
                .await;
            let _ = entry.respond.send(expired_decision);
            tracing::warn!(
                %request_id,
                expired_at = %entry.request.expires_at,
                arrived_at = %now,
                "Slack approval callback arrived after expiry; refused"
            );
            return true;
        }

        let outcome = match action_id {
            "approve" => Outcome::Approve,
            _ => Outcome::Deny,
        };

        let decision = ApprovalDecision {
            request_id,
            outcome,
            approver: Approver::Slack {
                user_id: user_id.to_string(),
                message_ts: message_ts.to_string(),
            },
            reason: None,
            decided_at: now,
        };

        // An approval that cannot be audited is denied.
        let decision = self.audit.record_decision(decision).await;

        // Update the Slack message to show the resolved state.
        self.finalize_resolution(&entry.request, decision.outcome, user_id, &entry.channel_ts)
            .await;

        let _ = entry.respond.send(decision);
        true
    }

    /// Take the channel_ts for a pending request (used when CLI wins the race).
    pub fn take_channel_ts(&self, request_id: &Uuid) -> Option<(ApprovalRequest, String)> {
        self.pending
            .remove(request_id)
            .and_then(|(_, entry)| entry.channel_ts.map(|ts| (entry.request, ts)))
    }

    /// Update a Slack message to show the final resolved state.
    pub async fn finalize_resolution(
        &self,
        req: &ApprovalRequest,
        outcome: Outcome,
        approver_label: &str,
        channel_ts: &Option<String>,
    ) {
        let ts = match channel_ts {
            Some(ts) => ts,
            None => return,
        };

        let resolved = blocks::resolved_blocks(req, outcome, approver_label);

        let body = serde_json::json!({
            "channel": self.config.channel_id,
            "ts": ts,
            "blocks": resolved,
            "text": format!("{:?}: {} [{}]", outcome, req.tool, req.risk_label),
        });

        let result = self
            .client
            .post("https://slack.com/api/chat.update")
            .header("Authorization", format!("Bearer {}", self.config.bot_token))
            .header("Content-Type", "application/json; charset=utf-8")
            .json(&body)
            .send()
            .await;

        match result {
            Ok(_) => {
                let _ = self
                    .audit
                    .log_slack_finalized(req.request_id, outcome)
                    .await;
            }
            Err(e) => {
                tracing::error!("Failed to finalize Slack message: {e}");
                let _ = self
                    .audit
                    .log_error(req.request_id, &format!("finalize failed: {e}"))
                    .await;
            }
        }
    }

    /// Return the signing secret for HMAC verification.
    pub fn signing_secret(&self) -> &str {
        &self.config.signing_secret
    }

    /// Address the callback HTTP server should bind to.
    pub fn callback_bind(&self) -> std::net::IpAddr {
        self.config.callback_bind
    }

    /// Check if there is a pending approval for the given request ID.
    pub fn has_pending(&self, request_id: &Uuid) -> bool {
        self.pending.contains_key(request_id)
    }
}

/// Errors from Slack API operations.
#[derive(Debug, thiserror::Error)]
pub enum SlackError {
    #[error("Slack HTTP error: {0}")]
    Http(String),
    #[error("Slack API error: {0}")]
    Api(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::ApprovalAuditLogger;

    fn make_config() -> ResolvedSlackConfig {
        ResolvedSlackConfig {
            bot_token: "xoxb-test".into(),
            signing_secret: "test-secret".into(),
            channel_id: "C123".into(),
            callback_port: 3456,
            callback_bind: std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            approver_user_ids: vec!["U_APPROVER".into()],
        }
    }

    fn relay(dir: &tempfile::TempDir) -> SlackApprovalRelay {
        let audit = Arc::new(ApprovalAuditLogger::new(dir.path().join("audit.jsonl")));
        SlackApprovalRelay::new(make_config(), audit)
    }

    fn register_pending(
        relay: &SlackApprovalRelay,
        ts: &str,
    ) -> (Uuid, oneshot::Receiver<ApprovalDecision>) {
        let request_id = Uuid::new_v4();
        let (respond, decision) = oneshot::channel();
        relay.pending.insert(
            request_id,
            PendingApproval {
                request: ApprovalRequest {
                    request_id,
                    context_id: "ctx".into(),
                    agent_name: "agent".into(),
                    tool: "tool".into(),
                    args_redacted: serde_json::json!({}),
                    target: "host".into(),
                    risk_label: "high".into(),
                    requested_at: Utc::now(),
                    expires_at: Utc::now() + chrono::Duration::minutes(5),
                },
                respond,
                channel_ts: Some(ts.to_string()),
            },
        );
        (request_id, decision)
    }

    #[test]
    fn callback_is_accepted_only_from_an_approver_on_the_posted_message() {
        let dir = tempfile::tempdir().unwrap();
        let relay = relay(&dir);
        let posted = Some("111.222");

        assert_eq!(
            relay.callback_rejection(posted, "U_APPROVER", "C123", "111.222"),
            None
        );
        // Missing user, and a workspace member who is not an approver.
        assert!(relay
            .callback_rejection(posted, "", "C123", "111.222")
            .is_some());
        assert!(relay
            .callback_rejection(posted, "unknown", "C123", "111.222")
            .is_some());
        assert!(relay
            .callback_rejection(posted, "U_OTHER", "C123", "111.222")
            .is_some());
        // Right approver, wrong channel or message.
        assert!(relay
            .callback_rejection(posted, "U_APPROVER", "C999", "111.222")
            .is_some());
        assert!(relay
            .callback_rejection(posted, "U_APPROVER", "C123", "999.000")
            .is_some());
        assert!(relay
            .callback_rejection(posted, "U_APPROVER", "C123", "")
            .is_some());
        assert!(relay
            .callback_rejection(None, "U_APPROVER", "C123", "")
            .is_some());
    }

    #[tokio::test]
    async fn refused_callback_leaves_the_request_pending() {
        let dir = tempfile::tempdir().unwrap();
        let relay = relay(&dir);
        let (request_id, mut decision) = register_pending(&relay, "111.222");

        for (user, channel, ts) in [
            ("U_OTHER", "C123", "111.222"),
            ("", "C123", "111.222"),
            ("U_APPROVER", "C999", "111.222"),
            ("U_APPROVER", "C123", "999.000"),
        ] {
            assert!(
                !relay
                    .handle_callback(request_id, "approve", user, channel, ts)
                    .await
            );
            assert!(relay.has_pending(&request_id));
            assert!(decision.try_recv().is_err());
        }
    }

    #[tokio::test]
    async fn callback_after_another_channel_decided_records_no_second_decision() {
        let dir = tempfile::tempdir().unwrap();
        let relay = relay(&dir);
        let (request_id, decision) = register_pending(&relay, "111.222");
        // The dispatcher stopped listening: the terminal already decided.
        drop(decision);

        assert!(
            !relay
                .handle_callback(request_id, "approve", "U_APPROVER", "C123", "111.222")
                .await
        );
        let log = std::fs::read_to_string(dir.path().join("audit.jsonl")).unwrap_or_default();
        // Only the refusal is logged; no decision is written.
        assert!(log.contains("already decided on another channel"));
        assert_eq!(log.lines().count(), 1);

        // The entry stays until the dispatcher takes it to finalize the message.
        assert!(relay.take_channel_ts(&request_id).is_some());
        assert!(!relay.has_pending(&request_id));
    }

    #[test]
    fn has_pending_false_initially() {
        let dir = tempfile::tempdir().unwrap();
        let audit = Arc::new(ApprovalAuditLogger::new(dir.path().join("audit.jsonl")));
        let relay = SlackApprovalRelay::new(make_config(), audit);
        assert!(!relay.has_pending(&Uuid::new_v4()));
    }

    #[test]
    fn signing_secret_accessor() {
        let dir = tempfile::tempdir().unwrap();
        let audit = Arc::new(ApprovalAuditLogger::new(dir.path().join("audit.jsonl")));
        let relay = SlackApprovalRelay::new(make_config(), audit);
        assert_eq!(relay.signing_secret(), "test-secret");
    }
}
