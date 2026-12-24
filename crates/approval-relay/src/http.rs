use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
    Router,
};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::sync::Arc;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::slack_relay::SlackApprovalRelay;

type HmacSha256 = Hmac<Sha256>;

/// Maximum allowed age (in seconds) between the Slack request timestamp and
/// the current clock before the request is rejected. Mirrors Slack's own
/// guidance of five minutes for replay protection.
///
/// `u64` so we can compare against `i128::unsigned_abs()` without a lossy
/// cast — see `verify_signature` below. Mirrors the pattern in
/// `crates/channel-adapter/src/adapters/slack/signature.rs`.
const MAX_TIMESTAMP_AGE_SECS: u64 = 300;

/// Application state for the Axum HTTP server.
#[derive(Clone)]
struct AppState {
    relay: Arc<SlackApprovalRelay>,
}

/// Create the Axum router for handling Slack interaction callbacks.
pub fn slack_callback_router(relay: Arc<SlackApprovalRelay>) -> Router {
    let state = AppState { relay };
    Router::new()
        .route("/slack/interactions", post(handle_interaction))
        .with_state(state)
}

/// Handle a Slack interaction payload (button press callback).
async fn handle_interaction(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    // Verify HMAC-SHA256 signature
    let timestamp = headers
        .get("X-Slack-Request-Timestamp")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let signature = headers
        .get("X-Slack-Signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let body_str = String::from_utf8_lossy(&body);

    if !verify_signature(
        state.relay.signing_secret(),
        timestamp,
        &body_str,
        signature,
    ) {
        tracing::warn!("Invalid Slack signature");
        return StatusCode::UNAUTHORIZED;
    }

    // Parse the payload
    let payload_str = if let Some(encoded) = body_str.strip_prefix("payload=") {
        urlencoding::decode(encoded)
            .unwrap_or_default()
            .into_owned()
    } else {
        body_str.into_owned()
    };

    let payload: serde_json::Value = match serde_json::from_str(&payload_str) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("Failed to parse Slack payload: {e}");
            return StatusCode::BAD_REQUEST;
        }
    };

    // Extract action details
    let actions = match payload["actions"].as_array() {
        Some(a) if !a.is_empty() => a,
        _ => return StatusCode::OK, // No actions, acknowledge
    };

    let action = &actions[0];
    let action_id = action["action_id"].as_str().unwrap_or("");
    let value = action["value"].as_str().unwrap_or("");
    // A callback without a user cannot be attributed to an approver.
    let user_id = match payload["user"]["id"].as_str() {
        Some(id) if !id.is_empty() => id,
        _ => {
            tracing::warn!("Slack interaction has no user id; refused");
            return StatusCode::FORBIDDEN;
        }
    };
    let (channel_id, message_ts) = callback_origin(&payload);

    let request_id = match Uuid::parse_str(value) {
        Ok(id) => id,
        Err(_) => {
            tracing::warn!("Invalid request_id in action value: {value}");
            return StatusCode::BAD_REQUEST;
        }
    };

    if state
        .relay
        .handle_callback(request_id, action_id, user_id, channel_id, message_ts)
        .await
    {
        StatusCode::OK
    } else {
        StatusCode::FORBIDDEN
    }
}

/// Channel id and message timestamp the interaction came from. Empty strings
/// when absent, which never match a posted message.
fn callback_origin(payload: &serde_json::Value) -> (&str, &str) {
    let channel_id = payload["channel"]["id"]
        .as_str()
        .or_else(|| payload["container"]["channel_id"].as_str())
        .unwrap_or("");
    let message_ts = payload["message"]["ts"]
        .as_str()
        .or_else(|| payload["container"]["message_ts"].as_str())
        .unwrap_or("");
    (channel_id, message_ts)
}

/// Verify a Slack request signature using HMAC-SHA256.
///
/// Rejects requests whose `X-Slack-Request-Timestamp` is more than
/// `MAX_TIMESTAMP_AGE_SECS` seconds away from the current wall clock. Without
/// the freshness check a captured payload could be replayed at any point in
/// the future.
fn verify_signature(signing_secret: &str, timestamp: &str, body: &str, expected: &str) -> bool {
    // Reject missing or unparseable timestamps.
    let ts: i64 = match timestamp.parse() {
        Ok(t) => t,
        Err(_) => {
            tracing::warn!("Slack request has missing/invalid X-Slack-Request-Timestamp");
            return false;
        }
    };
    // Widen to i128 so adversarial timestamps near i64::MIN/MAX cannot
    // overflow the subtraction (debug builds panic; release builds wrap
    // and could let a stale request slip through the freshness check).
    // Mirrors the channel-adapter Slack signature verifier.
    let now: i64 = chrono::Utc::now().timestamp();
    let delta = (now as i128).saturating_sub(ts as i128).unsigned_abs();
    if delta > (MAX_TIMESTAMP_AGE_SECS as u128) {
        tracing::warn!(
            "Slack request timestamp {} outside ±{}s window (now={})",
            ts,
            MAX_TIMESTAMP_AGE_SECS,
            now
        );
        return false;
    }

    let sig_basestring = format!("v0:{timestamp}:{body}");

    let mut mac = match HmacSha256::new_from_slice(signing_secret.as_bytes()) {
        Ok(m) => m,
        Err(_) => return false,
    };
    mac.update(sig_basestring.as_bytes());
    let result = mac.finalize();
    let computed = format!("v0={}", hex::encode(result.into_bytes()));

    computed.as_bytes().ct_eq(expected.as_bytes()).into()
}

/// Start the Slack callback HTTP server.
///
/// Binds the address from the relay's configuration, `127.0.0.1` unless
/// `callback_bind` says otherwise.
pub async fn serve_slack_callbacks(
    relay: Arc<SlackApprovalRelay>,
    port: u16,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let addr = std::net::SocketAddr::new(relay.callback_bind(), port);
    let app = slack_callback_router(relay);
    tracing::info!("Slack callback server listening on {addr}");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_valid_signature() {
        let secret = "8f742231b10e8888abcd99yez56789d0";
        // Use the current timestamp so the freshness check passes.
        let timestamp = chrono::Utc::now().timestamp().to_string();
        let body = "token=xyzz0WbapA4vBCDEFasx0YGkhA&team_id=T1DC2JH3J";

        // Compute the expected signature
        let sig_basestring = format!("v0:{timestamp}:{body}");
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(sig_basestring.as_bytes());
        let result = mac.finalize();
        let expected = format!("v0={}", hex::encode(result.into_bytes()));

        assert!(verify_signature(secret, &timestamp, body, &expected));
    }

    #[test]
    fn verify_invalid_signature() {
        // Stale timestamp "123" is also rejected by the freshness check,
        // which is stronger than just rejecting the bad HMAC.
        assert!(!verify_signature("secret", "123", "body", "v0=wrong"));
    }

    #[test]
    fn verify_empty_secret() {
        // Empty secret should still work (not panic)
        assert!(!verify_signature("", "123", "body", "v0=bad"));
    }

    #[test]
    fn verify_rejects_stale_timestamp() {
        let secret = "8f742231b10e8888abcd99yez56789d0";
        // Timestamp from 2018 — well outside the freshness window.
        let stale_ts = "1531420618";
        let body = "token=xyz";
        let sig_basestring = format!("v0:{stale_ts}:{body}");
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(sig_basestring.as_bytes());
        let expected = format!("v0={}", hex::encode(mac.finalize().into_bytes()));
        // Even with a valid HMAC, the request must be rejected as stale.
        assert!(!verify_signature(secret, stale_ts, body, &expected));
    }

    #[test]
    fn callback_origin_reads_channel_and_message() {
        let payload = serde_json::json!({
            "channel": {"id": "C123"},
            "message": {"ts": "111.222"},
        });
        assert_eq!(callback_origin(&payload), ("C123", "111.222"));

        let payload = serde_json::json!({
            "container": {"channel_id": "C456", "message_ts": "333.444"},
        });
        assert_eq!(callback_origin(&payload), ("C456", "333.444"));

        assert_eq!(callback_origin(&serde_json::json!({})), ("", ""));
    }

    fn signed_request(secret: &str, payload: &serde_json::Value) -> (HeaderMap, Bytes) {
        let body = format!("payload={}", urlencoding::encode(&payload.to_string()));
        let timestamp = chrono::Utc::now().timestamp().to_string();
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(format!("v0:{timestamp}:{body}").as_bytes());
        let signature = format!("v0={}", hex::encode(mac.finalize().into_bytes()));

        let mut headers = HeaderMap::new();
        headers.insert("x-slack-request-timestamp", timestamp.parse().unwrap());
        headers.insert("x-slack-signature", signature.parse().unwrap());
        (headers, Bytes::from(body))
    }

    #[tokio::test]
    async fn signed_interaction_without_user_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let audit = Arc::new(crate::audit::ApprovalAuditLogger::new(
            dir.path().join("audit.jsonl"),
        ));
        let secret = "test-secret";
        let relay = Arc::new(SlackApprovalRelay::new(
            crate::config::ResolvedSlackConfig {
                bot_token: "xoxb-test".into(),
                signing_secret: secret.into(),
                channel_id: "C123".into(),
                callback_port: 3456,
                callback_bind: std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                approver_user_ids: vec!["U_APPROVER".into()],
            },
            audit,
        ));

        let payload = serde_json::json!({
            "actions": [{"action_id": "approve", "value": Uuid::new_v4().to_string()}],
            "channel": {"id": "C123"},
            "message": {"ts": "111.222"},
        });
        let (headers, body) = signed_request(secret, &payload);
        let response = handle_interaction(State(AppState { relay }), headers, body)
            .await
            .into_response();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn verify_rejects_unparseable_timestamp() {
        assert!(!verify_signature("secret", "not-a-number", "body", "v0=x"));
    }
}
