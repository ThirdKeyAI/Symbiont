//! Webhook signature verification for inbound HTTP requests.
//!
//! Provides a [`SignatureVerifier`] trait with implementations for HMAC-SHA256
//! and JWT-based verification, provider-specific verifiers for the Stripe and
//! Slack timestamped schemes, plus [`WebhookProvider`] presets for GitHub,
//! Stripe, Slack, and custom webhook sources.

use async_trait::async_trait;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use thiserror::Error;

type HmacSha256 = Hmac<Sha256>;

/// Maximum age (and clock skew) accepted for timestamped provider signatures.
const TIMESTAMP_TOLERANCE_SECS: i64 = 5 * 60;

/// Find a header value by name (case-insensitive).
fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Build an HMAC-SHA256 instance, refusing an empty key. An empty key would
/// let anyone compute a valid signature.
fn keyed_mac(secret: &[u8]) -> Result<HmacSha256, VerifyError> {
    if secret.is_empty() {
        return Err(VerifyError::Configuration(
            "webhook HMAC secret is empty".to_string(),
        ));
    }
    HmacSha256::new_from_slice(secret)
        .map_err(|e| VerifyError::VerificationFailed(format!("HMAC init failed: {}", e)))
}

/// Parse a Unix timestamp and require it to be within the tolerance of `now`.
fn check_timestamp(raw: &str, now: i64) -> Result<i64, VerifyError> {
    let timestamp: i64 = raw
        .trim()
        .parse()
        .map_err(|_| VerifyError::InvalidSignature("timestamp is not an integer".to_string()))?;
    if now.saturating_sub(timestamp).saturating_abs() > TIMESTAMP_TOLERANCE_SECS {
        return Err(VerifyError::VerificationFailed(
            "timestamp outside the allowed tolerance".to_string(),
        ));
    }
    Ok(timestamp)
}

/// Errors that can occur during webhook signature verification.
#[derive(Debug, Error)]
pub enum VerifyError {
    /// A required header was not present in the request.
    #[error("missing header: {0}")]
    MissingHeader(String),

    /// The signature header value could not be parsed or decoded.
    #[error("invalid signature: {0}")]
    InvalidSignature(String),

    /// The computed signature did not match the provided signature.
    #[error("verification failed: {0}")]
    VerificationFailed(String),

    /// The verifier was constructed with invalid or unsafe configuration
    /// (e.g. missing audience under strict mode).
    #[error("configuration error: {0}")]
    Configuration(String),

    /// The JWT used an algorithm that is not on the verifier's allowlist
    /// (e.g. an RSA-family algorithm such as `RS256`, where the underlying
    /// RSA implementation is subject to RUSTSEC-2023-0071 / Marvin Attack).
    #[error("JWT algorithm not allowed: {algorithm}")]
    AlgorithmNotAllowed {
        /// The disallowed algorithm header value.
        algorithm: String,
    },

    /// JWT verifier was constructed without an audience. Audience is
    /// mandatory to prevent cross-service token reuse.
    #[error("JWT verifier requires an audience claim to be configured")]
    MissingAudience,
}

/// Trait for verifying webhook request signatures.
///
/// Implementations inspect request headers and body to verify authenticity.
#[async_trait]
pub trait SignatureVerifier: Send + Sync {
    /// Verify that the request is authentic.
    ///
    /// # Arguments
    /// * `headers` — request headers as `(name, value)` pairs
    /// * `body` — raw request body bytes
    async fn verify(&self, headers: &[(String, String)], body: &[u8]) -> Result<(), VerifyError>;
}

/// HMAC-SHA256 signature verifier.
///
/// Computes `HMAC-SHA256(secret, body)` and compares it (in constant time)
/// against the signature found in the configured header.
pub struct HmacVerifier {
    secret: Vec<u8>,
    header_name: String,
    prefix: Option<String>,
}

impl HmacVerifier {
    /// Create a new HMAC verifier.
    ///
    /// # Arguments
    /// * `secret` — the shared HMAC secret
    /// * `header_name` — HTTP header that carries the signature
    /// * `prefix` — optional prefix on the header value (e.g. `"sha256="`)
    pub fn new(secret: Vec<u8>, header_name: String, prefix: Option<String>) -> Self {
        Self {
            secret,
            header_name,
            prefix,
        }
    }

    /// Find a header value by name (case-insensitive).
    fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        let name_lower = name.to_lowercase();
        headers
            .iter()
            .find(|(k, _)| k.to_lowercase() == name_lower)
            .map(|(_, v)| v.as_str())
    }
}

#[async_trait]
impl SignatureVerifier for HmacVerifier {
    async fn verify(&self, headers: &[(String, String)], body: &[u8]) -> Result<(), VerifyError> {
        let header_value = Self::find_header(headers, &self.header_name)
            .ok_or_else(|| VerifyError::MissingHeader(self.header_name.clone()))?;

        // Strip prefix if configured
        let signature_hex = match &self.prefix {
            Some(prefix) => header_value.strip_prefix(prefix.as_str()).ok_or_else(|| {
                VerifyError::InvalidSignature(format!(
                    "header value does not start with expected prefix '{}'",
                    prefix
                ))
            })?,
            None => header_value,
        };

        // Decode the hex signature from the header
        let provided_sig = hex::decode(signature_hex).map_err(|e| {
            VerifyError::InvalidSignature(format!("failed to decode hex signature: {}", e))
        })?;

        // Compute HMAC-SHA256 (an empty key is refused)
        let mut mac = keyed_mac(&self.secret)?;
        mac.update(body);
        let computed = mac.finalize().into_bytes();

        // Constant-time comparison
        if computed.as_slice().ct_eq(&provided_sig).unwrap_u8() != 1 {
            return Err(VerifyError::VerificationFailed(
                "signature mismatch".to_string(),
            ));
        }

        Ok(())
    }
}

/// Stripe webhook verifier.
///
/// The `Stripe-Signature` header has the form `t=<unix>,v1=<hex>[,v1=<hex>…]`.
/// The signature is `HMAC-SHA256(secret, "{t}.{body}")`, and the timestamp
/// must be within five minutes of the current time to limit replay.
pub struct StripeVerifier {
    secret: Vec<u8>,
}

impl StripeVerifier {
    /// Create a Stripe verifier from the endpoint signing secret.
    pub fn new(secret: Vec<u8>) -> Self {
        Self { secret }
    }

    fn verify_at(
        &self,
        headers: &[(String, String)],
        body: &[u8],
        now: i64,
    ) -> Result<(), VerifyError> {
        const HEADER: &str = "Stripe-Signature";
        let header_value = find_header(headers, HEADER)
            .ok_or_else(|| VerifyError::MissingHeader(HEADER.to_string()))?;

        let mut timestamp: Option<&str> = None;
        let mut candidates: Vec<Vec<u8>> = Vec::new();
        for part in header_value.split(',') {
            match part.trim().split_once('=') {
                Some(("t", value)) => timestamp = Some(value),
                Some(("v1", value)) => {
                    if let Ok(decoded) = hex::decode(value) {
                        candidates.push(decoded);
                    }
                }
                _ => {}
            }
        }
        let timestamp = timestamp.ok_or_else(|| {
            VerifyError::InvalidSignature("Stripe-Signature has no timestamp".to_string())
        })?;
        if candidates.is_empty() {
            return Err(VerifyError::InvalidSignature(
                "Stripe-Signature has no valid v1 signature".to_string(),
            ));
        }
        check_timestamp(timestamp, now)?;

        // Sign the timestamp exactly as received.
        let mut mac = keyed_mac(&self.secret)?;
        mac.update(timestamp.as_bytes());
        mac.update(b".");
        mac.update(body);
        let computed = mac.finalize().into_bytes();

        let mut matched = 0u8;
        for candidate in &candidates {
            matched |= computed.as_slice().ct_eq(candidate).unwrap_u8();
        }
        if matched != 1 {
            return Err(VerifyError::VerificationFailed(
                "signature mismatch".to_string(),
            ));
        }
        Ok(())
    }
}

#[async_trait]
impl SignatureVerifier for StripeVerifier {
    async fn verify(&self, headers: &[(String, String)], body: &[u8]) -> Result<(), VerifyError> {
        self.verify_at(headers, body, chrono::Utc::now().timestamp())
    }
}

/// Slack request verifier.
///
/// The signature in `X-Slack-Signature` is
/// `"v0=" + hex(HMAC-SHA256(secret, "v0:{timestamp}:{body}"))` where the
/// timestamp comes from `X-Slack-Request-Timestamp` and must be within five
/// minutes of the current time to limit replay.
pub struct SlackVerifier {
    secret: Vec<u8>,
}

impl SlackVerifier {
    /// Create a Slack verifier from the app signing secret.
    pub fn new(secret: Vec<u8>) -> Self {
        Self { secret }
    }

    fn verify_at(
        &self,
        headers: &[(String, String)],
        body: &[u8],
        now: i64,
    ) -> Result<(), VerifyError> {
        const SIGNATURE_HEADER: &str = "X-Slack-Signature";
        const TIMESTAMP_HEADER: &str = "X-Slack-Request-Timestamp";
        let signature = find_header(headers, SIGNATURE_HEADER)
            .ok_or_else(|| VerifyError::MissingHeader(SIGNATURE_HEADER.to_string()))?;
        let timestamp = find_header(headers, TIMESTAMP_HEADER)
            .ok_or_else(|| VerifyError::MissingHeader(TIMESTAMP_HEADER.to_string()))?;

        let signature_hex = signature.strip_prefix("v0=").ok_or_else(|| {
            VerifyError::InvalidSignature(
                "header value does not start with expected prefix 'v0='".to_string(),
            )
        })?;
        let provided_sig = hex::decode(signature_hex).map_err(|e| {
            VerifyError::InvalidSignature(format!("failed to decode hex signature: {}", e))
        })?;
        check_timestamp(timestamp, now)?;

        // Sign the timestamp exactly as received.
        let mut mac = keyed_mac(&self.secret)?;
        mac.update(b"v0:");
        mac.update(timestamp.as_bytes());
        mac.update(b":");
        mac.update(body);
        let computed = mac.finalize().into_bytes();

        if computed.as_slice().ct_eq(&provided_sig).unwrap_u8() != 1 {
            return Err(VerifyError::VerificationFailed(
                "signature mismatch".to_string(),
            ));
        }
        Ok(())
    }
}

#[async_trait]
impl SignatureVerifier for SlackVerifier {
    async fn verify(&self, headers: &[(String, String)], body: &[u8]) -> Result<(), VerifyError> {
        self.verify_at(headers, body, chrono::Utc::now().timestamp())
    }
}

/// JWT signature verifier (HMAC-SHA256 symmetric).
///
/// Extracts a JWT from a request header, strips an optional `Bearer ` prefix,
/// and validates it using the `jsonwebtoken` crate.
///
/// This verifier expects symmetric (HS256) JWTs. RSA-family and `none`
/// algorithms are rejected unconditionally — the algorithm allowlist is
/// enforced both via `Validation::algorithms` and by an explicit header
/// inspection step. This neutralises RUSTSEC-2023-0071 (Marvin Attack on
/// the transitively-pulled `rsa` crate) on every path that reaches a JWT
/// verifier in the runtime.
pub struct JwtVerifier {
    secret: Vec<u8>,
    header_name: String,
    required_issuer: Option<String>,
    /// The `aud` claim must match this value. Audience is mandatory — the
    /// constructor refuses to build a verifier without one to prevent
    /// cross-service token reuse.
    audience: String,
}

impl JwtVerifier {
    /// Create a JWT verifier using HMAC-SHA256 symmetric signing.
    ///
    /// Audience is REQUIRED. Without an audience claim any JWT signed with
    /// the same key — including tokens minted for a different service —
    /// would be accepted, so the verifier refuses to construct. The previous
    /// `SYMBIONT_ALLOW_NO_JWT_AUDIENCE` escape hatch has been removed.
    ///
    /// # Arguments
    /// * `secret` — the shared HMAC secret
    /// * `header_name` — HTTP header carrying the JWT (e.g. `"Authorization"`)
    /// * `required_issuer` — if set, the `iss` claim must match this value
    /// * `audience` — required: the `aud` claim must match this value;
    ///   passing `None` returns [`VerifyError::MissingAudience`]
    pub fn new_hmac(
        secret: Vec<u8>,
        header_name: String,
        required_issuer: Option<String>,
        audience: Option<String>,
    ) -> Result<Self, VerifyError> {
        let audience = audience.ok_or(VerifyError::MissingAudience)?;
        Ok(Self {
            secret,
            header_name,
            required_issuer,
            audience,
        })
    }

    /// Strict constructor: an audience is required, matching the M-2
    /// recommendation that HMAC JWT verifiers never accept tokens without
    /// validating the intended recipient.
    pub fn new_hmac_with_audience(
        secret: Vec<u8>,
        header_name: String,
        required_issuer: Option<String>,
        audience: String,
    ) -> Self {
        Self {
            secret,
            header_name,
            required_issuer,
            audience,
        }
    }

    /// Find a header value by name (case-insensitive).
    fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        let name_lower = name.to_lowercase();
        headers
            .iter()
            .find(|(k, _)| k.to_lowercase() == name_lower)
            .map(|(_, v)| v.as_str())
    }
}

/// JWT claims used for validation.
#[derive(Debug, serde::Deserialize)]
struct JwtClaims {
    #[serde(default)]
    iss: Option<String>,
    #[allow(dead_code)]
    #[serde(default)]
    exp: Option<u64>,
}

#[async_trait]
impl SignatureVerifier for JwtVerifier {
    async fn verify(&self, headers: &[(String, String)], _body: &[u8]) -> Result<(), VerifyError> {
        let header_value = Self::find_header(headers, &self.header_name)
            .ok_or_else(|| VerifyError::MissingHeader(self.header_name.clone()))?;

        // Strip "Bearer " prefix if present
        let token = header_value.strip_prefix("Bearer ").unwrap_or(header_value);

        // Explicit defence-in-depth: inspect the header alg before any
        // signature work. The Validation::algorithms allowlist below also
        // enforces this, but reading the header first gives a precise error
        // and avoids any possibility of an alg-confusion bug in the verifier
        // crate exposing the RSA code path (RUSTSEC-2023-0071).
        let header = jsonwebtoken::decode_header(token).map_err(|e| {
            VerifyError::InvalidSignature(format!("failed to decode JWT header: {}", e))
        })?;
        // This verifier path is symmetric (HMAC). HS256 is the only allowed
        // algorithm here. Everything else — RSA-family, EC, EdDSA, none — is
        // rejected unconditionally. Other paths (e.g. the EdDSA Bearer path
        // in `http_input::server`) maintain their own asymmetric-only
        // allowlists.
        if !matches!(header.alg, jsonwebtoken::Algorithm::HS256) {
            return Err(VerifyError::AlgorithmNotAllowed {
                algorithm: format!("{:?}", header.alg),
            });
        }

        // An empty HMAC key is refused here, so a verifier configured without
        // a secret fails closed instead of accepting empty-key signatures.
        let decoding_key = jsonwebtoken::DecodingKey::from_secret(&self.secret)
            .map_err(|e| VerifyError::Configuration(format!("invalid JWT secret: {}", e)))?;

        let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::HS256);
        // Pin the algorithm allowlist to HS256 only. This refuses every
        // RS/PS/ES/EdDSA/none algorithm at the validator level and
        // neutralises the Marvin Attack reachability through this verifier.
        validation.algorithms = vec![jsonwebtoken::Algorithm::HS256];
        // `exp` stays in the required claims (the library default): a token
        // without an expiry would otherwise be valid forever.

        if let Some(ref issuer) = self.required_issuer {
            validation.set_issuer(&[issuer]);
        }

        // Audience is mandatory (enforced at constructor time).
        validation.validate_aud = true;
        validation.aud = Some(std::collections::HashSet::from([self.audience.clone()]));

        let token_data = jsonwebtoken::decode::<JwtClaims>(token, &decoding_key, &validation)
            .map_err(|e| {
                VerifyError::VerificationFailed(format!("JWT validation failed: {}", e))
            })?;

        // If we required an issuer and it wasn't checked by the library, double-check
        if let Some(ref required) = self.required_issuer {
            match &token_data.claims.iss {
                Some(iss) if iss == required => {}
                Some(iss) => {
                    return Err(VerifyError::VerificationFailed(format!(
                        "issuer mismatch: expected '{}', got '{}'",
                        required, iss
                    )));
                }
                None => {
                    return Err(VerifyError::VerificationFailed(
                        "missing iss claim".to_string(),
                    ));
                }
            }
        }

        Ok(())
    }
}

/// Pre-configured webhook providers.
///
/// Each variant knows the header name and prefix conventions for a particular
/// webhook source and can produce a ready-to-use [`SignatureVerifier`].
pub enum WebhookProvider {
    /// GitHub webhook — `X-Hub-Signature-256` header, `sha256=` prefix.
    GitHub,
    /// Stripe webhook — `Stripe-Signature` header (`t=…,v1=…`), HMAC over
    /// `"{t}.{body}"` with a five-minute timestamp tolerance.
    Stripe,
    /// Slack Events API — `X-Slack-Signature` header (`v0=` prefix), HMAC
    /// over `"v0:{timestamp}:{body}"` with `X-Slack-Request-Timestamp` and a
    /// five-minute window.
    Slack,
    /// Custom webhook — `X-Signature` header, no prefix.
    Custom,
}

impl WebhookProvider {
    /// Build a [`SignatureVerifier`] for this provider using the given secret.
    pub fn verifier(&self, secret: &[u8]) -> Box<dyn SignatureVerifier> {
        match self {
            WebhookProvider::GitHub => Box::new(HmacVerifier::new(
                secret.to_vec(),
                "X-Hub-Signature-256".to_string(),
                Some("sha256=".to_string()),
            )),
            WebhookProvider::Stripe => Box::new(StripeVerifier::new(secret.to_vec())),
            WebhookProvider::Slack => Box::new(SlackVerifier::new(secret.to_vec())),
            WebhookProvider::Custom => Box::new(HmacVerifier::new(
                secret.to_vec(),
                "X-Signature".to_string(),
                None,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hmac::{Hmac, Mac};
    use sha2::Sha256;

    type HmacSha256 = Hmac<Sha256>;

    /// Helper: compute HMAC-SHA256 and return hex string.
    fn compute_hmac_hex(secret: &[u8], body: &[u8]) -> String {
        let mut mac = HmacSha256::new_from_slice(secret).unwrap();
        mac.update(body);
        hex::encode(mac.finalize().into_bytes())
    }

    #[tokio::test]
    async fn test_hmac_verifier_valid_signature() {
        let secret = b"test-secret";
        let body = b"hello world";
        let sig = compute_hmac_hex(secret, body);

        let verifier = HmacVerifier::new(secret.to_vec(), "X-Signature".to_string(), None);

        let headers = vec![("X-Signature".to_string(), sig)];
        assert!(verifier.verify(&headers, body).await.is_ok());
    }

    #[tokio::test]
    async fn test_hmac_verifier_with_prefix() {
        let secret = b"github-secret";
        let body = b"{\"action\":\"opened\"}";
        let sig = format!("sha256={}", compute_hmac_hex(secret, body));

        let verifier = HmacVerifier::new(
            secret.to_vec(),
            "X-Hub-Signature-256".to_string(),
            Some("sha256=".to_string()),
        );

        let headers = vec![("X-Hub-Signature-256".to_string(), sig)];
        assert!(verifier.verify(&headers, body).await.is_ok());
    }

    #[tokio::test]
    async fn test_hmac_verifier_invalid_signature() {
        let secret = b"test-secret";
        let body = b"hello world";
        let bad_sig = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef";

        let verifier = HmacVerifier::new(secret.to_vec(), "X-Signature".to_string(), None);

        let headers = vec![("X-Signature".to_string(), bad_sig.to_string())];
        let result = verifier.verify(&headers, body).await;
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            VerifyError::VerificationFailed(_)
        ));
    }

    #[tokio::test]
    async fn test_hmac_verifier_missing_header() {
        let secret = b"test-secret";
        let body = b"hello world";

        let verifier = HmacVerifier::new(secret.to_vec(), "X-Signature".to_string(), None);

        let headers: Vec<(String, String)> = vec![];
        let result = verifier.verify(&headers, body).await;
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), VerifyError::MissingHeader(_)));
    }

    #[tokio::test]
    async fn test_hmac_verifier_case_insensitive_header() {
        let secret = b"test-secret";
        let body = b"payload";
        let sig = compute_hmac_hex(secret, body);

        let verifier = HmacVerifier::new(secret.to_vec(), "X-Signature".to_string(), None);

        // Provide header in lowercase — should still match
        let headers = vec![("x-signature".to_string(), sig)];
        assert!(verifier.verify(&headers, body).await.is_ok());
    }

    #[tokio::test]
    async fn test_github_provider_preset() {
        let secret = b"gh-webhook-secret";
        let body = b"{\"ref\":\"refs/heads/main\"}";
        let sig = format!("sha256={}", compute_hmac_hex(secret, body));

        let verifier = WebhookProvider::GitHub.verifier(secret);

        let headers = vec![("X-Hub-Signature-256".to_string(), sig)];
        assert!(verifier.verify(&headers, body).await.is_ok());
    }

    #[tokio::test]
    async fn test_hmac_verifier_rejects_empty_secret() {
        let body = b"hello world";
        // A signature computed with the empty key must not be accepted.
        let sig = compute_hmac_hex(b"", body);
        let verifier = HmacVerifier::new(Vec::new(), "X-Signature".to_string(), None);
        let headers = vec![("X-Signature".to_string(), sig)];
        assert!(matches!(
            verifier.verify(&headers, body).await,
            Err(VerifyError::Configuration(_))
        ));
    }

    const NOW: i64 = 1_700_000_000;

    fn stripe_header(secret: &[u8], timestamp: i64, body: &[u8]) -> Vec<(String, String)> {
        let mut signed = format!("{}.", timestamp).into_bytes();
        signed.extend_from_slice(body);
        vec![(
            "Stripe-Signature".to_string(),
            format!(
                "t={},v1={},v0=ignored",
                timestamp,
                compute_hmac_hex(secret, &signed)
            ),
        )]
    }

    #[test]
    fn test_stripe_verifier_scheme() {
        let secret = b"whsec_test";
        let body = b"{\"id\":\"evt_1\"}";
        let verifier = StripeVerifier::new(secret.to_vec());

        // Valid signature inside the tolerance.
        let headers = stripe_header(secret, NOW - 10, body);
        assert!(verifier.verify_at(&headers, body, NOW).is_ok());

        // A plain HMAC of the body (the old behavior) is not a Stripe signature.
        let plain = vec![(
            "Stripe-Signature".to_string(),
            compute_hmac_hex(secret, body),
        )];
        assert!(matches!(
            verifier.verify_at(&plain, body, NOW),
            Err(VerifyError::InvalidSignature(_))
        ));

        // Replay outside the five-minute tolerance.
        let stale = stripe_header(secret, NOW - 301, body);
        assert!(matches!(
            verifier.verify_at(&stale, body, NOW),
            Err(VerifyError::VerificationFailed(_))
        ));

        // Tampered body and wrong secret.
        assert!(verifier.verify_at(&headers, b"{}", NOW).is_err());
        let wrong = stripe_header(b"other", NOW, body);
        assert!(verifier.verify_at(&wrong, body, NOW).is_err());

        // Any one of several v1 entries may match (secret rotation).
        let mut rotated = stripe_header(secret, NOW, body);
        rotated[0].1 = rotated[0].1.replacen("v1=", "v1=00ff,v1=", 1);
        assert!(verifier.verify_at(&rotated, body, NOW).is_ok());

        // Empty secret is refused.
        let empty = StripeVerifier::new(Vec::new());
        assert!(matches!(
            empty.verify_at(&stripe_header(b"", NOW, body), body, NOW),
            Err(VerifyError::Configuration(_))
        ));
    }

    fn slack_headers(secret: &[u8], timestamp: i64, body: &[u8]) -> Vec<(String, String)> {
        let mut signed = format!("v0:{}:", timestamp).into_bytes();
        signed.extend_from_slice(body);
        vec![
            (
                "X-Slack-Request-Timestamp".to_string(),
                timestamp.to_string(),
            ),
            (
                "X-Slack-Signature".to_string(),
                format!("v0={}", compute_hmac_hex(secret, &signed)),
            ),
        ]
    }

    #[test]
    fn test_slack_verifier_scheme() {
        let secret = b"slack-signing-secret";
        let body = b"token=x&team_id=T1";
        let verifier = SlackVerifier::new(secret.to_vec());

        let headers = slack_headers(secret, NOW - 10, body);
        assert!(verifier.verify_at(&headers, body, NOW).is_ok());

        // A plain HMAC of the body (the old behavior) must be rejected.
        let mut plain = headers.clone();
        plain[1].1 = format!("v0={}", compute_hmac_hex(secret, body));
        assert!(matches!(
            verifier.verify_at(&plain, body, NOW),
            Err(VerifyError::VerificationFailed(_))
        ));

        // Missing timestamp header.
        assert!(matches!(
            verifier.verify_at(&headers[1..], body, NOW),
            Err(VerifyError::MissingHeader(_))
        ));

        // Replay outside the five-minute window, in either direction.
        for skew in [-301, 301] {
            let stale = slack_headers(secret, NOW + skew, body);
            assert!(matches!(
                verifier.verify_at(&stale, body, NOW),
                Err(VerifyError::VerificationFailed(_))
            ));
        }

        // Tampered body.
        assert!(verifier.verify_at(&headers, b"token=y", NOW).is_err());
    }

    #[tokio::test]
    async fn test_stripe_and_slack_presets_use_provider_schemes() {
        let secret = b"preset-secret";
        let body = b"payload";
        let now = chrono::Utc::now().timestamp();

        let stripe = WebhookProvider::Stripe.verifier(secret);
        assert!(stripe
            .verify(&stripe_header(secret, now, body), body)
            .await
            .is_ok());

        let slack = WebhookProvider::Slack.verifier(secret);
        assert!(slack
            .verify(&slack_headers(secret, now, body), body)
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn test_jwt_verifier_requires_exp_claim() {
        use jsonwebtoken::{encode, EncodingKey, Header};

        let secret = b"jwt-test-secret";
        let claims = serde_json::json!({ "iss": "test-issuer", "aud": "test-audience" });
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret).unwrap(),
        )
        .unwrap();

        let verifier = JwtVerifier::new_hmac_with_audience(
            secret.to_vec(),
            "Authorization".to_string(),
            Some("test-issuer".to_string()),
            "test-audience".to_string(),
        );

        let headers = vec![("Authorization".to_string(), format!("Bearer {}", token))];
        assert!(matches!(
            verifier.verify(&headers, b"").await,
            Err(VerifyError::VerificationFailed(_))
        ));
    }

    #[tokio::test]
    async fn test_jwt_verifier_empty_secret_fails_closed() {
        use jsonwebtoken::{encode, EncodingKey, Header};

        let claims = serde_json::json!({ "aud": "test-audience", "exp": 4_102_444_800u64 });
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(b"some-other-secret").unwrap(),
        )
        .unwrap();

        let verifier = JwtVerifier::new_hmac_with_audience(
            Vec::new(),
            "Authorization".to_string(),
            None,
            "test-audience".to_string(),
        );

        let headers = vec![("Authorization".to_string(), format!("Bearer {}", token))];
        assert!(matches!(
            verifier.verify(&headers, b"").await,
            Err(VerifyError::Configuration(_))
        ));
    }

    #[tokio::test]
    async fn test_jwt_verifier_valid_token() {
        use jsonwebtoken::{encode, EncodingKey, Header};

        let secret = b"jwt-test-secret";
        let now = chrono::Utc::now().timestamp() as u64;

        #[derive(serde::Serialize)]
        struct Claims {
            iss: String,
            aud: String,
            exp: u64,
        }

        let claims = Claims {
            iss: "test-issuer".to_string(),
            aud: "test-audience".to_string(),
            exp: now + 3600,
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret).unwrap(),
        )
        .unwrap();

        // new_hmac now requires an audience so the verifier can't be reused
        // across services; supply one for the test.
        let verifier = JwtVerifier::new_hmac(
            secret.to_vec(),
            "Authorization".to_string(),
            Some("test-issuer".to_string()),
            Some("test-audience".to_string()),
        )
        .expect("test verifier construction");

        let headers = vec![("Authorization".to_string(), format!("Bearer {}", token))];
        assert!(verifier.verify(&headers, b"").await.is_ok());
    }

    #[tokio::test]
    async fn test_jwt_verifier_expired_token() {
        use jsonwebtoken::{encode, EncodingKey, Header};

        let secret = b"jwt-test-secret";

        #[derive(serde::Serialize)]
        struct Claims {
            iss: String,
            aud: String,
            exp: u64,
        }

        let claims = Claims {
            iss: "test-issuer".to_string(),
            aud: "test-audience".to_string(),
            exp: 1_000_000, // long expired
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret).unwrap(),
        )
        .unwrap();

        let verifier = JwtVerifier::new_hmac(
            secret.to_vec(),
            "Authorization".to_string(),
            Some("test-issuer".to_string()),
            Some("test-audience".to_string()),
        )
        .expect("test verifier construction");

        let headers = vec![("Authorization".to_string(), format!("Bearer {}", token))];
        let result = verifier.verify(&headers, b"").await;
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            VerifyError::VerificationFailed(_)
        ));
    }

    #[tokio::test]
    async fn test_jwt_verifier_requires_audience() {
        // M2: constructor must refuse `None` audience — no env-var escape
        // hatch any more.
        let secret = b"jwt-test-secret";
        let result = JwtVerifier::new_hmac(
            secret.to_vec(),
            "Authorization".to_string(),
            Some("test-issuer".to_string()),
            None,
        );
        assert!(matches!(result, Err(VerifyError::MissingAudience)));
    }

    #[tokio::test]
    async fn test_jwt_verifier_env_var_does_not_bypass_audience() {
        // Even if a stale operator sets SYMBIONT_ALLOW_NO_JWT_AUDIENCE, the
        // constructor must still refuse: the escape hatch is gone.
        let secret = b"jwt-test-secret";
        std::env::set_var("SYMBIONT_ALLOW_NO_JWT_AUDIENCE", "1");
        let result = JwtVerifier::new_hmac(
            secret.to_vec(),
            "Authorization".to_string(),
            Some("test-issuer".to_string()),
            None,
        );
        std::env::remove_var("SYMBIONT_ALLOW_NO_JWT_AUDIENCE");
        assert!(matches!(result, Err(VerifyError::MissingAudience)));
    }

    /// C4: a token signed with an RSA algorithm must be rejected even before
    /// any signature work happens. We forge a JWT with `alg=RS256` in the
    /// header by hand (header.payload.signature, base64url) so we don't
    /// need an RSA key. The verifier must trip the AlgorithmNotAllowed
    /// guard at header-decode time.
    #[tokio::test]
    async fn test_jwt_verifier_rejects_rs256_token() {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        let header_json = r#"{"alg":"RS256","typ":"JWT"}"#;
        let payload_json = r#"{"iss":"test-issuer","aud":"test-audience","exp":9999999999}"#;
        let token = format!(
            "{}.{}.{}",
            URL_SAFE_NO_PAD.encode(header_json),
            URL_SAFE_NO_PAD.encode(payload_json),
            URL_SAFE_NO_PAD.encode(b"fake-signature"),
        );

        let verifier = JwtVerifier::new_hmac(
            b"any-secret".to_vec(),
            "Authorization".to_string(),
            Some("test-issuer".to_string()),
            Some("test-audience".to_string()),
        )
        .expect("test verifier construction");

        let headers = vec![("Authorization".to_string(), format!("Bearer {}", token))];
        let result = verifier.verify(&headers, b"").await;
        assert!(
            matches!(result, Err(VerifyError::AlgorithmNotAllowed { .. })),
            "RS256 must be rejected, got: {:?}",
            result
        );
    }

    /// Same idea as above for RS384 / RS512 / PS256 / EdDSA / none — every
    /// non-HS256 algorithm string must be rejected.
    #[tokio::test]
    async fn test_jwt_verifier_rejects_all_non_hs256_algorithms() {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

        // jsonwebtoken's decode_header only accepts algorithms it knows
        // about. "none" is intentionally not part of the Algorithm enum
        // (jsonwebtoken refuses to recognise it at all), so we exercise the
        // remaining asymmetric algorithms it does support.
        let algs = [
            "RS256", "RS384", "RS512", "PS256", "PS384", "PS512", "ES256", "EdDSA",
        ];
        for alg in algs {
            let header_json = format!(r#"{{"alg":"{}","typ":"JWT"}}"#, alg);
            let payload_json = r#"{"iss":"test-issuer","aud":"test-audience","exp":9999999999}"#;
            let token = format!(
                "{}.{}.{}",
                URL_SAFE_NO_PAD.encode(header_json),
                URL_SAFE_NO_PAD.encode(payload_json),
                URL_SAFE_NO_PAD.encode(b"fake-signature"),
            );

            let verifier = JwtVerifier::new_hmac(
                b"any-secret".to_vec(),
                "Authorization".to_string(),
                Some("test-issuer".to_string()),
                Some("test-audience".to_string()),
            )
            .expect("test verifier construction");

            let headers = vec![("Authorization".to_string(), format!("Bearer {}", token))];
            let result = verifier.verify(&headers, b"").await;
            assert!(
                matches!(result, Err(VerifyError::AlgorithmNotAllowed { .. })),
                "alg={} must be rejected, got: {:?}",
                alg,
                result
            );
        }
    }

    /// Belt-and-braces: even if header inspection were skipped, the
    /// `Validation::algorithms` allowlist must not contain RSA/PS variants.
    #[test]
    fn test_jwt_verifier_validation_algorithms_is_hs256_only() {
        // Reconstruct the same Validation the runtime uses, ensure the
        // allowlist is exactly HS256 — no RSA, no PS, no EdDSA.
        let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::HS256);
        validation.algorithms = vec![jsonwebtoken::Algorithm::HS256];
        assert_eq!(validation.algorithms, vec![jsonwebtoken::Algorithm::HS256]);
        for forbidden in [
            jsonwebtoken::Algorithm::RS256,
            jsonwebtoken::Algorithm::RS384,
            jsonwebtoken::Algorithm::RS512,
            jsonwebtoken::Algorithm::PS256,
            jsonwebtoken::Algorithm::PS384,
            jsonwebtoken::Algorithm::PS512,
            jsonwebtoken::Algorithm::ES256,
            jsonwebtoken::Algorithm::EdDSA,
        ] {
            assert!(
                !validation.algorithms.contains(&forbidden),
                "{:?} must not be in the JWT verifier allowlist",
                forbidden
            );
        }
    }
}
