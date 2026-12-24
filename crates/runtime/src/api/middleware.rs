//! HTTP middleware for the API server
//!
//! This module contains middleware implementations for request processing,
//! authentication, rate limiting, and other cross-cutting concerns.

#[cfg(feature = "http-api")]
use axum::{extract::Request, http::StatusCode, middleware::Next, response::Response};

#[cfg(feature = "http-api")]
use subtle::ConstantTimeEq;

#[cfg(feature = "http-api")]
use governor::{
    clock::DefaultClock,
    state::{InMemoryState, NotKeyed},
    Quota, RateLimiter,
};

#[cfg(feature = "http-api")]
use std::{
    net::{IpAddr, SocketAddr},
    num::NonZeroU32,
    sync::{Arc, Once, OnceLock},
};

/// Fires the loud "ApiKeyStore configured but empty — falling back to
/// legacy env-var auth" error exactly once per process. See
/// SECURITY_AUDIT.md L3.
#[cfg(feature = "http-api")]
static EMPTY_KEYSTORE_FALLBACK_WARN: Once = Once::new();

/// Fires the legacy-token deprecation warning once per process: a client that
/// polls would otherwise write one line per request.
#[cfg(feature = "http-api")]
static LEGACY_TOKEN_WARN: Once = Once::new();

#[cfg(feature = "http-api")]
use dashmap::DashMap;

#[cfg(feature = "http-api")]
use axum::extract::ConnectInfo;

#[cfg(feature = "http-api")]
use std::env;

/// A single CIDR range used for trusted proxy matching.
#[cfg(feature = "http-api")]
#[derive(Debug, Clone)]
struct TrustedProxyCidr {
    addr: IpAddr,
    prefix_len: u8,
}

#[cfg(feature = "http-api")]
impl TrustedProxyCidr {
    fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Some((addr_str, prefix_str)) = s.split_once('/') {
            let addr = addr_str.parse::<IpAddr>().ok()?;
            let prefix_len = prefix_str.parse::<u8>().ok()?;
            let max_prefix = if addr.is_ipv4() { 32 } else { 128 };
            if prefix_len > max_prefix {
                return None;
            }
            Some(Self { addr, prefix_len })
        } else {
            let addr = s.parse::<IpAddr>().ok()?;
            let prefix_len = if addr.is_ipv4() { 32 } else { 128 };
            Some(Self { addr, prefix_len })
        }
    }

    fn contains(&self, ip: &IpAddr) -> bool {
        match (self.addr, ip) {
            (IpAddr::V4(net), IpAddr::V4(candidate)) => {
                if self.prefix_len == 0 {
                    return true;
                }
                if self.prefix_len >= 32 {
                    return net == *candidate;
                }
                let mask = u32::MAX << (32 - self.prefix_len);
                (u32::from(net) & mask) == (u32::from(*candidate) & mask)
            }
            (IpAddr::V6(net), IpAddr::V6(candidate)) => {
                if self.prefix_len == 0 {
                    return true;
                }
                if self.prefix_len >= 128 {
                    return net == *candidate;
                }
                let mask = u128::MAX << (128 - self.prefix_len);
                (u128::from(net) & mask) == (u128::from(*candidate) & mask)
            }
            _ => false,
        }
    }
}

/// Set of trusted proxy CIDRs. Only requests originating from these addresses
/// will have their `X-Forwarded-For` / `X-Real-IP` headers respected.
#[cfg(feature = "http-api")]
#[derive(Debug)]
struct TrustedProxies {
    cidrs: Vec<TrustedProxyCidr>,
}

#[cfg(feature = "http-api")]
impl TrustedProxies {
    fn is_trusted(&self, ip: &IpAddr) -> bool {
        self.cidrs.iter().any(|cidr| cidr.contains(ip))
    }
}

#[cfg(feature = "http-api")]
static TRUSTED_PROXIES: OnceLock<TrustedProxies> = OnceLock::new();

/// Initialize the trusted proxy configuration from the `SYMBIONT_TRUSTED_PROXIES`
/// environment variable. The value should be a comma-separated list of IP
/// addresses or CIDR ranges (e.g. `"127.0.0.1,10.0.0.0/8,172.16.0.0/12"`).
///
/// If the variable is unset or empty, **no** proxies are trusted and forwarded
/// headers (`X-Forwarded-For`, `X-Real-IP`) are always ignored — the connecting
/// IP is used directly for rate limiting and logging.
#[cfg(feature = "http-api")]
pub(crate) fn init_trusted_proxies() {
    TRUSTED_PROXIES.get_or_init(|| {
        let cidrs: Vec<TrustedProxyCidr> = env::var("SYMBIONT_TRUSTED_PROXIES")
            .unwrap_or_default()
            .split(',')
            .filter_map(|s| {
                let s = s.trim();
                if s.is_empty() {
                    return None;
                }
                match TrustedProxyCidr::parse(s) {
                    Some(cidr) => {
                        tracing::info!("Trusted proxy: {}", s);
                        Some(cidr)
                    }
                    None => {
                        tracing::warn!("Invalid trusted proxy entry, skipping: {}", s);
                        None
                    }
                }
            })
            .collect();

        if cidrs.is_empty() {
            tracing::info!(
                "No trusted proxies configured — forwarded headers will be ignored. \
                 Set SYMBIONT_TRUSTED_PROXIES to trust proxy headers."
            );
        }

        TrustedProxies { cidrs }
    });
}

/// Extract W3C traceparent from request headers.
/// Returns the traceparent string if present and valid.
#[cfg(feature = "http-api")]
pub fn extract_traceparent(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// Authentication middleware for bearer token validation.
///
/// Authentication strategy (fail-closed):
///
/// 1. If an [`ApiKeyStore`](super::api_keys::ApiKeyStore) extension is present
///    **and** contains at least one record, authentication is performed
///    exclusively against the key store. The legacy env-var path is skipped
///    entirely so a leaked static token cannot bypass per-agent controls.
///
/// 2. If no key store is configured (or it is empty), the middleware falls
///    back to the `SYMBIONT_API_TOKEN` environment variable with
///    constant-time comparison. A deprecation warning is emitted on every
///    successful legacy auth to encourage migration.
///
/// 3. If neither mechanism can authenticate the request, `401 Unauthorized`
///    is returned.
#[cfg(feature = "http-api")]
pub async fn auth_middleware(request: Request, next: Next) -> Result<Response, StatusCode> {
    let auth_value = request
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .ok_or(StatusCode::UNAUTHORIZED)?;

    if !auth_value.starts_with("Bearer ") {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let token = &auth_value[7..];

    // --- Primary path: per-agent API key store ---
    let key_store: Option<Arc<super::api_keys::ApiKeyStore>> = request
        .extensions()
        .get::<Arc<super::api_keys::ApiKeyStore>>()
        .cloned();

    if let Some(store) = &key_store {
        if store.has_records() {
            // Key store is the sole authority — do NOT fall through to the
            // legacy env-var token. This prevents a leaked static token from
            // bypassing per-agent, rotatable, Argon2-hashed keys.
            return match store.validate_key(token) {
                Some(validated) => {
                    tracing::info!(
                        "Authenticated via API key store: key_id={}",
                        validated.key_id
                    );
                    // Attach the validated key to request extensions so handlers
                    // can enforce per-agent authorization (e.g. sender spoofing,
                    // inbox theft on messaging endpoints).
                    let caller =
                        super::invocations::AuthenticatedCaller::verified(token, Some(&validated));
                    let mut request = request;
                    request.extensions_mut().insert(caller);
                    request.extensions_mut().insert(validated);
                    Ok(next.run(request).await)
                }
                None => {
                    tracing::warn!("Authentication failed: key not found in API key store");
                    Err(StatusCode::UNAUTHORIZED)
                }
            };
        }
        // Empty keystore + configured — this is a misconfiguration; the
        // operator wired up a key store but populated zero records, and
        // we're about to silently fall through to the legacy
        // SYMBIONT_API_TOKEN env-var path. Log loudly exactly once per
        // process so this surfaces in ops dashboards. See
        // SECURITY_AUDIT.md L3.
        EMPTY_KEYSTORE_FALLBACK_WARN.call_once(|| {
            tracing::error!(
                "ApiKeyStore is configured but contains no records — falling back to legacy \
                 SYMBIONT_API_TOKEN env-var auth. This is a misconfiguration; populate the \
                 keystore or remove its configuration."
            );
        });
    }

    // --- Legacy fallback: static SYMBIONT_API_TOKEN env var ---
    // Only reachable when no key store with records is configured.
    //
    // Operators can flip SYMBIONT_REFUSE_LEGACY_API_TOKEN=1 to refuse the
    // legacy single-token path entirely — useful once an API key store is
    // in place and the operator wants to ensure the env token isn't still
    // being accepted (e.g., leaked via a container inspect or process list).
    if refuse_legacy_api_token() {
        tracing::warn!(
            "SYMBIONT_REFUSE_LEGACY_API_TOKEN=1; refusing authentication without a \
             valid API key store entry"
        );
        return Err(StatusCode::UNAUTHORIZED);
    }

    // An empty SYMBIONT_API_TOKEN counts as unset: comparing against it would
    // authenticate an empty bearer token.
    let expected_token = legacy_api_token().ok_or_else(|| {
        tracing::error!(
            "No API key store configured and SYMBIONT_API_TOKEN not set (or empty) — \
             all requests will be rejected. Configure an API key store or set \
             SYMBIONT_API_TOKEN for development."
        );
        StatusCode::UNAUTHORIZED
    })?;

    if !bool::from(token.as_bytes().ct_eq(expected_token.as_bytes())) {
        tracing::warn!("Authentication failed: invalid token provided");
        return Err(StatusCode::UNAUTHORIZED);
    }

    LEGACY_TOKEN_WARN.call_once(|| {
        tracing::warn!(
            "Authenticated via legacy SYMBIONT_API_TOKEN — this is deprecated. \
             Migrate to the API key store (--api-keys-file) for per-agent keys, \
             Argon2 hashing, and key rotation. Set SYMBIONT_REFUSE_LEGACY_API_TOKEN=1 \
             once migration is complete to disable the env-var fallback."
        );
    });
    let caller = super::invocations::AuthenticatedCaller::verified(token, None);
    let mut request = request;
    request.extensions_mut().insert(caller);
    Ok(next.run(request).await)
}

/// Maximum number of per-IP rate limiter entries to prevent unbounded memory growth.
/// When exceeded, stale entries (oldest `last_seen`) are evicted; if eviction
/// cannot free space, requests from new IPs are rejected with `429` until
/// space frees up (fail-closed: an attacker must not be able to switch rate
/// limiting off by filling the table).
#[cfg(feature = "http-api")]
const MAX_RATE_LIMIT_ENTRIES: usize = 100_000;

/// Per-IP rate limiter with a last-access timestamp for eviction.
#[cfg(feature = "http-api")]
struct IpRateLimiterEntry {
    limiter: Arc<RateLimiter<NotKeyed, InMemoryState, DefaultClock>>,
    last_seen: std::time::Instant,
}

/// Global rate limiter store for per-IP rate limiting
#[cfg(feature = "http-api")]
static RATE_LIMITERS: OnceLock<DashMap<IpAddr, IpRateLimiterEntry>> = OnceLock::new();

/// Get or create a rate limiter for a specific IP address.
///
/// If the map exceeds `MAX_RATE_LIMIT_ENTRIES`, stale entries older than 10
/// minutes are evicted. If the map is still over capacity after eviction,
/// `None` is returned and the caller must reject the request.
#[cfg(feature = "http-api")]
fn get_rate_limiter_for_ip(
    ip: IpAddr,
) -> Option<Arc<RateLimiter<NotKeyed, InMemoryState, DefaultClock>>> {
    let limiters = RATE_LIMITERS.get_or_init(DashMap::new);
    rate_limiter_in(limiters, ip, MAX_RATE_LIMIT_ENTRIES)
}

/// Capacity-bounded lookup/insert on a rate limiter table.
#[cfg(feature = "http-api")]
fn rate_limiter_in(
    limiters: &DashMap<IpAddr, IpRateLimiterEntry>,
    ip: IpAddr,
    max_entries: usize,
) -> Option<Arc<RateLimiter<NotKeyed, InMemoryState, DefaultClock>>> {
    let now = std::time::Instant::now();

    // If the entry already exists, update last_seen and return it
    if let Some(mut entry) = limiters.get_mut(&ip) {
        entry.last_seen = now;
        return Some(Arc::clone(&entry.limiter));
    }

    // Need to insert a new entry — check capacity first
    if limiters.len() >= max_entries {
        // Evict entries not seen in the last 10 minutes
        if let Some(eviction_threshold) = now.checked_sub(std::time::Duration::from_secs(600)) {
            limiters.retain(|_, entry| entry.last_seen > eviction_threshold);
        }

        if limiters.len() >= max_entries {
            // Still over capacity after eviction — the caller rejects.
            tracing::warn!(
                ip = %ip,
                entries = limiters.len(),
                "Rate limiter map at capacity after eviction — rejecting new IP"
            );
            return None;
        }
    }

    // Create a rate limiter: 100 requests per minute (roughly 1.67 requests per second)
    let quota = Quota::per_minute(NonZeroU32::new(100).unwrap());
    let limiter = Arc::new(RateLimiter::direct(quota));
    limiters.insert(
        ip,
        IpRateLimiterEntry {
            limiter: Arc::clone(&limiter),
            last_seen: now,
        },
    );
    Some(limiter)
}

/// Pick the client address out of an `X-Forwarded-For` value.
///
/// Each proxy appends the address it received the request from, so only the
/// rightmost entries are trustworthy; everything to the left of the first
/// untrusted hop is caller-controlled. Walk from the right, skip addresses
/// that belong to trusted proxies, and return the first one that does not.
/// If every entry is a trusted proxy the leftmost one is returned. An entry
/// that is not an IP address ends the walk with `None`.
#[cfg(feature = "http-api")]
fn client_ip_from_forwarded(forwarded: &str, trusted: &TrustedProxies) -> Option<IpAddr> {
    let mut leftmost_trusted = None;
    for entry in forwarded.rsplit(',') {
        let ip = entry.trim().parse::<IpAddr>().ok()?;
        if !trusted.is_trusted(&ip) {
            return Some(ip);
        }
        leftmost_trusted = Some(ip);
    }
    leftmost_trusted
}

/// Extract the client IP address from a request.
///
/// Uses Axum's [`ConnectInfo`] to obtain the real connecting IP. Forwarded
/// headers (`X-Forwarded-For`, `X-Real-IP`) are only respected when the
/// connecting IP belongs to a trusted proxy (see [`init_trusted_proxies`]).
/// This prevents attackers from spoofing their IP to bypass rate limiting
/// when the server is directly exposed to the internet.
///
/// Returns `None` when the connecting IP cannot be determined **and** no
/// forwarded headers are available from a trusted proxy. Callers should
/// reject these requests rather than falling back to a shared default
/// bucket (which would be a DoS vector).
#[cfg(feature = "http-api")]
fn extract_client_ip(request: &Request) -> Option<IpAddr> {
    let connecting_ip: Option<IpAddr> = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip());

    let from_trusted_proxy = connecting_ip
        .as_ref()
        .and_then(|ip| TRUSTED_PROXIES.get().map(|tp| tp.is_trusted(ip)))
        .unwrap_or(false);

    if from_trusted_proxy {
        // Connection is from a trusted proxy — respect forwarded headers.
        // The leftmost X-Forwarded-For entries are supplied by the caller, so
        // walk from the right and skip trusted proxy hops. Repeated header
        // lines are joined in order, as a single list.
        let forwarded: Vec<&str> = request
            .headers()
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect();
        if !forwarded.is_empty() {
            if let Some(ip) = TRUSTED_PROXIES
                .get()
                .and_then(|trusted| client_ip_from_forwarded(&forwarded.join(","), trusted))
            {
                return Some(ip);
            }
        }

        // Try X-Real-IP header
        if let Some(real_ip) = request.headers().get("x-real-ip") {
            if let Ok(real_ip_str) = real_ip.to_str() {
                if let Ok(ip) = real_ip_str.parse::<IpAddr>() {
                    return Some(ip);
                }
            }
        }
    } else if request.headers().contains_key("x-forwarded-for")
        || request.headers().contains_key("x-real-ip")
    {
        tracing::debug!(
            connecting_ip = ?connecting_ip,
            "Ignoring forwarded headers from untrusted source. \
             Set SYMBIONT_TRUSTED_PROXIES to trust proxy headers.",
        );
    }

    connecting_ip
}

/// Rate limiting middleware using token bucket algorithm
///
/// This middleware implements per-IP rate limiting with a token bucket algorithm.
/// Each IP address gets 100 requests per minute (approximately 1.67 RPS).
///
/// Rate limiters are stored in a global concurrent HashMap and are created
/// on-demand for each unique IP address.
///
/// If the client IP cannot be determined the request is rejected with
/// `400 Bad Request` to avoid funnelling unknown traffic into a single
/// shared bucket (which would be a DoS amplification vector).
#[cfg(feature = "http-api")]
pub async fn rate_limit_middleware(request: Request, next: Next) -> Result<Response, StatusCode> {
    let client_ip = match extract_client_ip(&request) {
        Some(ip) => ip,
        None => {
            tracing::warn!("Rejecting request: could not determine client IP");
            return Err(StatusCode::BAD_REQUEST);
        }
    };

    let rate_limiter = match get_rate_limiter_for_ip(client_ip) {
        Some(rl) => rl,
        None => {
            // The per-IP rate-limit table is at capacity even after evicting
            // stale entries. Fail closed: serving the request unmetered would
            // let a flood of unique addresses disable rate limiting.
            tracing::warn!(
                ip = %client_ip,
                "rate-limit table at capacity; rejecting request"
            );
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
    };

    match rate_limiter.check() {
        Ok(_) => Ok(next.run(request).await),
        Err(_) => {
            tracing::warn!("Rate limit exceeded for IP: {}", client_ip);
            Err(StatusCode::TOO_MANY_REQUESTS)
        }
    }
}

/// Enhanced request logging middleware with structured logging
///
/// Logs comprehensive request details including:
/// - HTTP method and URI
/// - Response status code and processing latency
/// - Client IP address and response body size
/// - Uses structured logging with tracing spans for request grouping
#[cfg(feature = "http-api")]
pub async fn logging_middleware(request: Request, next: Next) -> Result<Response, StatusCode> {
    use std::time::Instant;

    // Extract request details
    let method = request.method().clone();
    let uri = request.uri().clone();
    let client_ip =
        extract_client_ip(&request).unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));

    // Create a structured span for this request
    let span = tracing::info_span!(
        "http_request",
        method = %method,
        uri = %uri,
        client_ip = %client_ip,
        status_code = tracing::field::Empty,
        latency_ms = tracing::field::Empty,
        response_size = tracing::field::Empty,
    );

    let _guard = span.enter();

    // Record start time for latency calculation
    let start_time = Instant::now();

    tracing::info!("Processing request");

    // Process the request
    let response = next.run(request).await;

    // Calculate latency
    let latency = start_time.elapsed();
    let latency_ms = latency.as_millis() as u64;

    // Extract response details
    let status_code = response.status();

    // Try to extract response body size from Content-Length header
    let response_size = response
        .headers()
        .get("content-length")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    // Record additional fields in the span
    span.record("status_code", status_code.as_u16());
    span.record("latency_ms", latency_ms);
    span.record("response_size", response_size);

    // Log completion with all details
    tracing::info!(
        status_code = status_code.as_u16(),
        latency_ms = latency_ms,
        response_size = response_size,
        "Request completed"
    );

    Ok(response)
}

/// Security headers middleware
///
/// Adds essential security headers to all HTTP responses:
/// - Strict-Transport-Security: Enforces HTTPS connections
/// - X-Content-Type-Options: Prevents MIME type sniffing
/// - X-Frame-Options: Prevents clickjacking attacks
/// - Content-Security-Policy: Restricts resource loading
#[cfg(feature = "http-api")]
pub async fn security_headers_middleware(
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    use axum::http::HeaderValue;

    // Process the request
    let mut response = next.run(request).await;

    // Add security headers to the response
    let headers = response.headers_mut();

    headers.insert(
        "strict-transport-security",
        HeaderValue::from_static("max-age=63072000; includeSubDomains; preload"),
    );

    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );

    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));

    headers.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'self'; frame-ancestors 'none'"),
    );

    Ok(response)
}

/// Shared refusal policy for every transport accepting the legacy environment token.
#[cfg(feature = "http-api")]
pub(super) fn refuse_legacy_api_token() -> bool {
    std::env::var("SYMBIONT_REFUSE_LEGACY_API_TOKEN")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// The legacy `SYMBIONT_API_TOKEN`, if set to a non-empty value.
///
/// An empty or whitespace-only value is treated as unset so it can never be
/// matched by an empty bearer token.
#[cfg(feature = "http-api")]
pub(super) fn legacy_api_token() -> Option<String> {
    non_empty_token(env::var("SYMBIONT_API_TOKEN").ok())
}

#[cfg(feature = "http-api")]
fn non_empty_token(raw: Option<String>) -> Option<String> {
    raw.filter(|token| !token.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    #[test]
    fn empty_legacy_token_counts_as_unset() {
        assert_eq!(non_empty_token(None), None);
        assert_eq!(non_empty_token(Some(String::new())), None);
        assert_eq!(non_empty_token(Some("   ".to_string())), None);
        assert_eq!(
            non_empty_token(Some("synthetic".to_string())).as_deref(),
            Some("synthetic")
        );
    }

    #[test]
    fn forwarded_for_is_walked_from_the_right_past_trusted_proxies() {
        let trusted = TrustedProxies {
            cidrs: vec![TrustedProxyCidr::parse("10.0.0.0/8").unwrap()],
        };
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();

        // The spoofed leftmost entry is ignored; the address the outermost
        // trusted proxy saw wins.
        assert_eq!(
            client_ip_from_forwarded("1.2.3.4, 203.0.113.7, 10.0.0.2", &trusted),
            Some(ip("203.0.113.7"))
        );
        assert_eq!(
            client_ip_from_forwarded("203.0.113.7", &trusted),
            Some(ip("203.0.113.7"))
        );
        // Only trusted hops: fall back to the leftmost of them.
        assert_eq!(
            client_ip_from_forwarded("10.0.0.9, 10.0.0.2", &trusted),
            Some(ip("10.0.0.9"))
        );
        // Garbage reached before any untrusted address yields nothing.
        assert_eq!(
            client_ip_from_forwarded("unknown, 10.0.0.2", &trusted),
            None
        );
        assert_eq!(client_ip_from_forwarded("", &trusted), None);
    }

    #[test]
    fn full_rate_limit_table_rejects_new_addresses() {
        let table = DashMap::new();
        let ip = |last: u8| IpAddr::V4(Ipv4Addr::new(192, 0, 2, last));

        assert!(rate_limiter_in(&table, ip(1), 2).is_some());
        assert!(rate_limiter_in(&table, ip(2), 2).is_some());
        // At capacity with only fresh entries: a new address gets no limiter,
        // which the middleware turns into 429.
        assert!(rate_limiter_in(&table, ip(3), 2).is_none());
        assert_eq!(table.len(), 2);
        // Known addresses keep their limiter.
        assert!(rate_limiter_in(&table, ip(1), 2).is_some());
    }

    #[test]
    fn cidr_parse_ipv4_exact() {
        let cidr = TrustedProxyCidr::parse("10.0.0.1").unwrap();
        assert_eq!(cidr.prefix_len, 32);
        assert!(cidr.contains(&IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(!cidr.contains(&IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2))));
    }

    #[test]
    fn cidr_parse_ipv4_slash_24() {
        let cidr = TrustedProxyCidr::parse("192.168.1.0/24").unwrap();
        assert!(cidr.contains(&IpAddr::V4(Ipv4Addr::new(192, 168, 1, 0))));
        assert!(cidr.contains(&IpAddr::V4(Ipv4Addr::new(192, 168, 1, 255))));
        assert!(!cidr.contains(&IpAddr::V4(Ipv4Addr::new(192, 168, 2, 1))));
    }

    #[test]
    fn cidr_parse_ipv4_slash_8() {
        let cidr = TrustedProxyCidr::parse("10.0.0.0/8").unwrap();
        assert!(cidr.contains(&IpAddr::V4(Ipv4Addr::new(10, 255, 255, 255))));
        assert!(!cidr.contains(&IpAddr::V4(Ipv4Addr::new(11, 0, 0, 1))));
    }

    #[test]
    fn cidr_parse_ipv4_slash_0_matches_all() {
        let cidr = TrustedProxyCidr::parse("0.0.0.0/0").unwrap();
        assert!(cidr.contains(&IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4))));
        assert!(cidr.contains(&IpAddr::V4(Ipv4Addr::new(255, 255, 255, 255))));
    }

    #[test]
    fn cidr_ipv4_does_not_match_ipv6() {
        let cidr = TrustedProxyCidr::parse("0.0.0.0/0").unwrap();
        assert!(!cidr.contains(&IpAddr::V6(Ipv6Addr::LOCALHOST)));
    }

    #[test]
    fn cidr_parse_ipv6() {
        let cidr = TrustedProxyCidr::parse("::1").unwrap();
        assert!(cidr.contains(&IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(!cidr.contains(&IpAddr::V6(Ipv6Addr::UNSPECIFIED)));
    }

    #[test]
    fn cidr_rejects_invalid_prefix() {
        assert!(TrustedProxyCidr::parse("10.0.0.0/33").is_none());
        assert!(TrustedProxyCidr::parse("::1/129").is_none());
    }

    #[test]
    fn cidr_rejects_garbage() {
        assert!(TrustedProxyCidr::parse("not-an-ip").is_none());
        assert!(TrustedProxyCidr::parse("").is_none());
    }

    #[test]
    fn trusted_proxies_empty_trusts_nothing() {
        let tp = TrustedProxies { cidrs: vec![] };
        assert!(!tp.is_trusted(&IpAddr::V4(Ipv4Addr::LOCALHOST)));
    }

    #[test]
    fn trusted_proxies_matches_configured_ranges() {
        let tp = TrustedProxies {
            cidrs: vec![
                TrustedProxyCidr::parse("127.0.0.1").unwrap(),
                TrustedProxyCidr::parse("172.16.0.0/12").unwrap(),
            ],
        };
        assert!(tp.is_trusted(&IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(tp.is_trusted(&IpAddr::V4(Ipv4Addr::new(172, 17, 0, 1))));
        assert!(!tp.is_trusted(&IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
    }
}
