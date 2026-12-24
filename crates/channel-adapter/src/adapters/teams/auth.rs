//! Verify Bot Framework signatures and bind the inbound activity to its service URL.
use crate::{error::ChannelAdapterError, transport};
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// How long fetched Bot Framework signing keys are reused.
const JWKS_TTL: Duration = Duration::from_secs(60 * 60);
/// Minimum interval between refreshes triggered by a key ID that is absent
/// from a fresh cache. Bounds the outbound requests an unauthenticated caller
/// can cause by sending tokens with made-up key IDs.
const UNKNOWN_KID_TTL: Duration = Duration::from_secs(60);
/// Minimum interval between fetch attempts while no fresh key set is held.
const FETCH_RETRY_INTERVAL: Duration = Duration::from_secs(5);

const OPENID_METADATA_URL: &str =
    "https://login.botframework.com/v1/.well-known/openidconfiguration";
const BOT_FRAMEWORK_ISSUER: &str = "https://api.botframework.com";

#[derive(Debug, Serialize, Deserialize)]
pub struct BotFrameworkClaims {
    pub iss: String,
    pub aud: String,
    pub exp: usize,
    pub nbf: usize,
    #[serde(rename = "serviceurl", alias = "serviceUrl")]
    pub service_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenIdConfig {
    jwks_uri: String,
    issuer: String,
    id_token_signing_alg_values_supported: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct JwksResponse {
    keys: Vec<JwkKey>,
}

#[derive(Debug, Clone, Deserialize)]
struct JwkKey {
    kty: String,
    kid: Option<String>,
    n: Option<String>,
    e: Option<String>,
    alg: Option<String>,
    #[serde(rename = "use")]
    key_use: Option<String>,
    #[serde(default)]
    endorsements: Vec<String>,
}

fn rejected(message: &str) -> ChannelAdapterError {
    ChannelAdapterError::Auth(message.into())
}

/// Process-wide cache of the Bot Framework signing keys.
struct JwksCache {
    keys: Vec<JwkKey>,
    fetched_at: Option<Instant>,
    last_attempt: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum CacheAction {
    /// The cached key set is fresh and contains the key ID.
    UseCached,
    /// Fetch metadata and keys again.
    Refresh,
    /// Refuse without touching the network.
    Reject,
}

impl JwksCache {
    const fn new() -> Self {
        Self {
            keys: Vec::new(),
            fetched_at: None,
            last_attempt: None,
        }
    }

    fn action(&self, kid: &str, now: Instant) -> CacheAction {
        let fresh = self
            .fetched_at
            .is_some_and(|at| now.saturating_duration_since(at) < JWKS_TTL);
        let known = self.keys.iter().any(|key| key.kid.as_deref() == Some(kid));
        if fresh && known {
            return CacheAction::UseCached;
        }
        // A fresh cache without the key ID is either a rotation or a forged
        // token; an empty or expired cache needs a fetch. Both are throttled.
        let min_interval = if fresh {
            UNKNOWN_KID_TTL
        } else {
            FETCH_RETRY_INTERVAL
        };
        match self.last_attempt {
            Some(at) if now.saturating_duration_since(at) < min_interval => CacheAction::Reject,
            _ => CacheAction::Refresh,
        }
    }
}

static JWKS_CACHE: Mutex<JwksCache> = Mutex::const_new(JwksCache::new());

/// One HTTP client shared by every key fetch.
fn shared_client() -> Result<&'static reqwest::Client, ChannelAdapterError> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = transport::client()?;
    Ok(CLIENT.get_or_init(|| client))
}

/// Fetch the OpenID metadata and the signing keys it points to.
async fn fetch_signing_keys(client: &reqwest::Client) -> Result<Vec<JwkKey>, ChannelAdapterError> {
    let response = client
        .get(OPENID_METADATA_URL)
        .send()
        .await
        .map_err(|_| rejected("failed to fetch Bot Framework metadata"))?;
    let metadata: OpenIdConfig = transport::read_json(response, transport::METADATA_LIMIT).await?;
    if metadata.issuer != BOT_FRAMEWORK_ISSUER
        || !metadata
            .id_token_signing_alg_values_supported
            .iter()
            .any(|alg| alg == "RS256")
    {
        return Err(rejected(
            "untrusted Bot Framework issuer or signing algorithm",
        ));
    }
    let keys_url = transport::base_url(&metadata.jwks_uri, false)?;
    if keys_url.host_str() != Some("login.botframework.com")
        || keys_url.port_or_known_default() != Some(443)
    {
        return Err(rejected(
            "JWKS must remain on the Bot Framework metadata authority",
        ));
    }
    let response = client
        .get(keys_url)
        .send()
        .await
        .map_err(|_| rejected("failed to fetch Bot Framework keys"))?;
    let jwks: JwksResponse = transport::read_json(response, transport::METADATA_LIMIT).await?;
    Ok(jwks.keys)
}

/// Return the single cached key for `kid`, refreshing the cache when allowed.
async fn signing_key(kid: &str) -> Result<JwkKey, ChannelAdapterError> {
    // The lock is held across the fetch so concurrent requests share one
    // refresh instead of each starting their own.
    let mut cache = JWKS_CACHE.lock().await;
    let now = Instant::now();
    match cache.action(kid, now) {
        CacheAction::UseCached => {}
        CacheAction::Reject => return Err(rejected("no matching Bot Framework key")),
        CacheAction::Refresh => {
            cache.last_attempt = Some(now);
            let keys = fetch_signing_keys(shared_client()?).await?;
            cache.keys = keys;
            cache.fetched_at = Some(Instant::now());
        }
    }
    let mut matching = cache
        .keys
        .iter()
        .filter(|key| key.kid.as_deref() == Some(kid));
    let key = matching
        .next()
        .ok_or_else(|| rejected("no matching Bot Framework key"))?;
    if matching.next().is_some() {
        return Err(rejected(
            "ambiguous, invalid or unendorsed Teams signing key",
        ));
    }
    Ok(key.clone())
}

/// The legacy bypass argument is retained to reject old insecure configurations.
/// Every accepted request requires a current RSA signature from a Teams-endorsed key.
pub async fn validate_bot_framework_token(
    token: &str,
    client_id: &str,
    skip_jwks_verification: bool,
) -> Result<BotFrameworkClaims, ChannelAdapterError> {
    if skip_jwks_verification {
        return Err(rejected("Teams signature verification cannot be disabled"));
    }
    if token.len() > 16 * 1024 || client_id.is_empty() {
        return Err(rejected("invalid Teams token or audience"));
    }
    let header = decode_header(token).map_err(|_| rejected("invalid JWT header"))?;
    if header.alg != Algorithm::RS256 {
        return Err(rejected("Teams tokens require RS256"));
    }
    let kid = header
        .kid
        .filter(|id| !id.is_empty() && id.len() <= 256)
        .ok_or_else(|| rejected("JWT missing or invalid key ID"))?;
    let key = signing_key(&kid).await?;
    if key.kty != "RSA"
        || key.alg.as_deref().is_some_and(|alg| alg != "RS256")
        || key.key_use.as_deref().is_some_and(|usage| usage != "sig")
        || !key.endorsements.iter().any(|channel| channel == "msteams")
    {
        return Err(rejected(
            "ambiguous, invalid or unendorsed Teams signing key",
        ));
    }
    let n = key
        .n
        .as_deref()
        .ok_or_else(|| rejected("missing RSA modulus"))?;
    let e = key
        .e
        .as_deref()
        .ok_or_else(|| rejected("missing RSA exponent"))?;
    let key =
        DecodingKey::from_rsa_components(n, e).map_err(|_| rejected("invalid RSA components"))?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_required_spec_claims(&["exp", "nbf", "iss", "aud"]);
    validation.set_audience(&[client_id]);
    validation.set_issuer(&[BOT_FRAMEWORK_ISSUER]);
    validation.validate_nbf = true;
    validation.leeway = 300;
    let claims = decode::<BotFrameworkClaims>(token, &key, &validation)
        .map_err(|_| rejected("Teams signature or claims validation failed"))?
        .claims;
    if claims.nbf >= claims.exp {
        return Err(rejected("invalid Teams token validity interval"));
    }
    transport::base_url(
        claims
            .service_url
            .as_deref()
            .ok_or_else(|| rejected("missing signed service URL"))?,
        false,
    )?;
    Ok(claims)
}

pub(super) fn validate_activity(
    claims: &BotFrameworkClaims,
    activity: &super::events::Activity,
) -> Result<(), ChannelAdapterError> {
    if activity.channel_id.as_deref() != Some("msteams") {
        return Err(rejected("activity is not a Teams channel"));
    }
    let service = claims
        .service_url
        .as_deref()
        .ok_or_else(|| rejected("missing signed service URL"))?;
    transport::base_url(service, false)?;
    if activity.service_url.as_deref() != Some(service) {
        return Err(rejected("activity service URL does not match signed claim"));
    }
    Ok(())
}

/// Tenant placeholders used by multi-tenant bot registrations. They name no
/// single tenant, so there is nothing to compare an activity against.
const MULTI_TENANT_AUTHORITIES: [&str; 4] =
    ["botframework.com", "common", "organizations", "consumers"];

/// Require the activity to originate from the configured Azure AD tenant.
///
/// Enforced whenever `tenant_id` names a specific tenant; an activity that
/// omits its tenant is rejected in that case.
pub(super) fn validate_tenant(
    configured_tenant: &str,
    activity: &super::events::Activity,
) -> Result<(), ChannelAdapterError> {
    if configured_tenant.is_empty()
        || MULTI_TENANT_AUTHORITIES
            .iter()
            .any(|authority| configured_tenant.eq_ignore_ascii_case(authority))
    {
        return Ok(());
    }
    let tenant = activity
        .conversation
        .as_ref()
        .and_then(|conversation| conversation.tenant_id.as_deref());
    match tenant {
        Some(tenant) if tenant.eq_ignore_ascii_case(configured_tenant) => Ok(()),
        _ => Err(rejected("activity tenant does not match configured tenant")),
    }
}

pub fn extract_bearer_token(auth_header: &str) -> Option<&str> {
    auth_header.strip_prefix("Bearer ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn verification_bypass_and_oversized_tokens_are_refused_before_network() {
        assert!(validate_bot_framework_token("", "fixture", true)
            .await
            .is_err());
        assert!(
            validate_bot_framework_token(&"x".repeat(16 * 1024 + 1), "fixture", false)
                .await
                .is_err()
        );
    }

    fn cached_key(kid: &str) -> JwkKey {
        JwkKey {
            kty: "RSA".into(),
            kid: Some(kid.into()),
            n: None,
            e: None,
            alg: None,
            key_use: None,
            endorsements: vec!["msteams".into()],
        }
    }

    #[test]
    fn jwks_cache_reuses_fresh_keys_and_throttles_refreshes() {
        let start = Instant::now();

        // Empty cache: the first request fetches, an immediate retry does not.
        let mut cache = JwksCache::new();
        assert_eq!(cache.action("k1", start), CacheAction::Refresh);
        cache.last_attempt = Some(start);
        assert_eq!(cache.action("k1", start), CacheAction::Reject);
        assert_eq!(
            cache.action("k1", start + FETCH_RETRY_INTERVAL),
            CacheAction::Refresh
        );

        // Fresh cache: known key IDs never touch the network.
        cache.keys = vec![cached_key("k1")];
        cache.fetched_at = Some(start);
        assert_eq!(
            cache.action("k1", start + Duration::from_secs(1)),
            CacheAction::UseCached
        );
        assert_eq!(
            cache.action("k1", start + JWKS_TTL - Duration::from_secs(1)),
            CacheAction::UseCached
        );

        // Unknown key IDs are negatively cached for a short period.
        assert_eq!(
            cache.action("forged", start + Duration::from_secs(1)),
            CacheAction::Reject
        );
        assert_eq!(
            cache.action("forged", start + UNKNOWN_KID_TTL),
            CacheAction::Refresh
        );

        // Expired cache: refresh even for a known key ID.
        assert_eq!(cache.action("k1", start + JWKS_TTL), CacheAction::Refresh);
    }

    fn tenant_activity(tenant: Option<&str>) -> crate::adapters::teams::events::Activity {
        serde_json::from_value(serde_json::json!({
            "type": "message",
            "conversation": { "id": "conv-1", "tenantId": tenant },
        }))
        .unwrap()
    }

    #[test]
    fn tenant_is_enforced_when_a_specific_tenant_is_configured() {
        assert!(validate_tenant("tenant-a", &tenant_activity(Some("tenant-a"))).is_ok());
        assert!(validate_tenant("tenant-a", &tenant_activity(Some("TENANT-A"))).is_ok());
        assert!(validate_tenant("tenant-a", &tenant_activity(Some("tenant-b"))).is_err());
        assert!(validate_tenant("tenant-a", &tenant_activity(None)).is_err());
        // Multi-tenant authorities name no tenant to compare against.
        assert!(validate_tenant("botframework.com", &tenant_activity(Some("tenant-b"))).is_ok());
    }

    #[test]
    fn extract_bearer_token_valid() {
        let header = "Bearer eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.test.sig";
        let token = extract_bearer_token(header);
        assert_eq!(token, Some("eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.test.sig"));
    }

    #[test]
    fn extract_bearer_token_missing_prefix() {
        assert!(extract_bearer_token("Basic abc123").is_none());
        assert!(extract_bearer_token("").is_none());
        assert!(extract_bearer_token("bearer lowercase").is_none());
    }

    #[test]
    fn bot_framework_claims_deserialization() {
        let json = r#"{
            "iss": "https://api.botframework.com",
            "aud": "app-id-123",
            "exp": 9999999999,
            "nbf": 1000000000,
            "serviceurl": "https://smba.trafficmanager.net/teams/"
        }"#;
        let claims: BotFrameworkClaims = serde_json::from_str(json).unwrap();
        assert_eq!(claims.iss, "https://api.botframework.com");
        assert_eq!(claims.aud, "app-id-123");
        assert_eq!(
            claims.service_url.as_deref(),
            Some("https://smba.trafficmanager.net/teams/")
        );
    }
}
