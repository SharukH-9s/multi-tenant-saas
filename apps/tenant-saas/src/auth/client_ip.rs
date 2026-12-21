//! Client IP resolution for rate limiting.
//!
//! When `trusted_proxy_hops == 0`, always uses the TCP peer address.
//! When `N > 0`, reads the N-th-from-right address in `X-Forwarded-For`
//! (the right side is appended by proxies you control; the left side is client-controlled).
//!
//! IPv6 addresses are keyed by the **/64 prefix**: an attacker usually owns a whole /64
//! and could rotate addresses within it.
//!
//! Falls back to the shared `"unknown"` bucket when no address can be determined.
//! "unknown" is strict (never permissive): it uses the full IP/email capacity, not elevated.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::request::Parts,
};
use common_errors::AppError;

use crate::{app_state::AppState, domain::audit::AuditRequestMeta};

/// A normalized client IP string suitable for use in a Redis rate-limit key.
///
/// - IPv4: dotted decimal (e.g. `"1.2.3.4"`).
/// - IPv6: /64 prefix as `"hhhh:hhhh:hhhh:hhhh"` (lowercase hex, no leading zeros stripped).
/// - Unknown/fallback: `"unknown"` (counts against one shared bucket).
#[derive(Debug, Clone)]
pub struct ClientIp(pub String);

/// Resolves the effective client IP from the TCP peer address and the
/// `X-Forwarded-For` header, respecting the configured number of trusted proxy hops.
///
/// # Arguments
/// * `peer`          — The raw TCP peer IP (may be absent in tests using `oneshot`).
/// * `forwarded_for` — The raw value of `X-Forwarded-For` (comma-separated list, left = client).
/// * `hops`          — Number of proxies you trust in front of this service (0 = ignore header).
pub fn resolve_client_ip(peer: Option<IpAddr>, forwarded_for: Option<&str>, hops: u8) -> String {
    let ip = if hops == 0 {
        // Strict: never trust the XFF header when hops == 0.
        peer
    } else {
        // Pick the N-th entry from the right of XFF, where N = hops.
        // Standard reverse proxies append the peer IP of the previous hop, so the
        // rightmost `N - 1` entries are intermediate proxies and entry `len - N` is
        // the client IP as seen by the outermost trusted proxy.
        forwarded_for
            .and_then(|xff| pick_xff_entry(xff, hops))
            .or(peer)
    };

    match ip {
        Some(addr) => normalize_ip(addr),
        None => "unknown".to_string(),
    }
}

/// Picks the N-th entry from the right (`entries[entries.len() - hops]`) from a
/// comma-separated XFF value.
///
/// If the list has fewer than `hops` entries, returns `None` (falls back to TCP peer).
fn pick_xff_entry(xff: &str, hops: u8) -> Option<IpAddr> {
    let entries: Vec<&str> = xff.split(',').map(str::trim).collect();
    let n = hops as usize;
    if n == 0 || entries.len() < n {
        return None;
    }
    let idx = entries.len() - n;
    entries[idx].parse().ok()
}

/// Returns a normalized IP string for use in Redis keys.
///
/// IPv4-mapped IPv6 (`::ffff:a.b.c.d`) is unwrapped to IPv4 so dual-stack
/// sockets do not collapse unrelated IPv4 clients into a single `0000:0000:0000:0000`
/// /64 bucket. Native IPv6 is bucketed to its /64 prefix.
fn normalize_ip(addr: IpAddr) -> String {
    match addr {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                v4.to_string()
            } else {
                ipv6_prefix_64(v6)
            }
        }
    }
}

/// Returns the /64 prefix of an IPv6 address as `"hhhh:hhhh:hhhh:hhhh"`.
fn ipv6_prefix_64(addr: Ipv6Addr) -> String {
    let s = addr.segments();
    format!("{:04x}:{:04x}:{:04x}:{:04x}", s[0], s[1], s[2], s[3])
}

/// Axum extractor that resolves the client IP using `AppState::config.auth.trusted_proxy_hops`.
///
/// Requires the router to be served with `into_make_service_with_connect_info::<SocketAddr>()`.
/// Falls back gracefully when no `ConnectInfo` is available (e.g. in tests that use `oneshot`),
/// returning `"unknown"` which is counted against a shared bucket.
impl FromRequestParts<AppState> for ClientIp {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let peer_ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.ip());

        // Collect all X-Forwarded-For header values in arrival order (RFC 9110
        // allows proxies to add a separate header line instead of comma-joining).
        let xff = collect_xff_header(&parts.headers);

        let hops = state.config.auth.trusted_proxy_hops;
        let ip = resolve_client_ip(peer_ip, xff.as_deref(), hops);
        Ok(ClientIp(ip))
    }
}

fn collect_xff_header(headers: &axum::http::HeaderMap) -> Option<String> {
    let mut xff_iter = headers.get_all("x-forwarded-for").iter();
    xff_iter.next().map(|first| {
        let mut combined = first.to_str().unwrap_or("invalid").to_owned();
        for val in xff_iter {
            combined.push(',');
            combined.push_str(val.to_str().unwrap_or("invalid"));
        }
        combined
    })
}

/// Infallible Axum extractor capturing `x-request-id` and normalized `ClientIp`
/// for `audit_logs` provenance.
#[derive(Debug, Clone, Default)]
pub struct RequestAuditMeta(pub AuditRequestMeta);

impl FromRequestParts<AppState> for RequestAuditMeta {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let request_id = parts
            .headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let ClientIp(ip) = ClientIp::from_request_parts(parts, state).await?;
        Ok(RequestAuditMeta(AuditRequestMeta::sanitize(
            request_id,
            Some(ip),
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn v4(s: &str) -> Option<IpAddr> {
        Some(IpAddr::V4(s.parse::<Ipv4Addr>().unwrap()))
    }

    fn v6(s: &str) -> Option<IpAddr> {
        Some(IpAddr::V6(s.parse::<Ipv6Addr>().unwrap()))
    }

    // hops=0 — always use TCP peer, ignore XFF header entirely.
    #[test]
    fn hops_zero_ignores_xff() {
        let ip = resolve_client_ip(v4("1.2.3.4"), Some("9.9.9.9"), 0);
        assert_eq!(ip, "1.2.3.4");
    }

    // hops=1 — outermost trusted proxy appends the client IP as the rightmost entry.
    #[test]
    fn hops_one_picks_from_right() {
        // Direct client (no XFF) -> proxy sets XFF = "1.2.3.4" -> picks "1.2.3.4".
        let ip = resolve_client_ip(v4("127.0.0.1"), Some("1.2.3.4"), 1);
        assert_eq!(ip, "1.2.3.4");

        // Spoofing client sends "9.9.9.9" -> proxy appends real "1.2.3.4" -> ignores "9.9.9.9".
        let ip_spoofed = resolve_client_ip(v4("127.0.0.1"), Some("9.9.9.9, 1.2.3.4"), 1);
        assert_eq!(ip_spoofed, "1.2.3.4");
    }

    // hops=2 — two trusted proxies (e.g. CDN appends client IP, LB appends CDN IP).
    #[test]
    fn hops_two_picks_further_left() {
        // XFF = "spoof, client, cdn" -> len=3, idx=3-2=1 -> "client" (5.6.7.8)
        let ip = resolve_client_ip(v4("127.0.0.1"), Some("9.9.9.9, 5.6.7.8, 192.168.1.1"), 2);
        assert_eq!(ip, "5.6.7.8");
    }

    // IPv4-mapped IPv6 addresses are unwrapped to IPv4 rather than collapsing to ::ffff/64.
    #[test]
    fn ipv4_mapped_ipv6_unwraps_to_ipv4() {
        let ip = resolve_client_ip(v6("::ffff:203.0.113.9"), None, 0);
        assert_eq!(ip, "203.0.113.9");
    }

    // If XFF doesn't have enough entries, fall back to TCP peer.
    #[test]
    fn not_enough_xff_entries_falls_back_to_peer() {
        // XFF has 1 entry but hops=2 → falls back to peer (1.2.3.4)
        let ip = resolve_client_ip(v4("1.2.3.4"), Some("9.9.9.9"), 2);
        assert_eq!(ip, "1.2.3.4");
    }

    // IPv6 addresses are bucketed to the /64 prefix.
    #[test]
    fn ipv6_is_keyed_by_64_prefix() {
        let ip = resolve_client_ip(v6("2001:db8:1234:5678:abcd:ef01:2345:6789"), None, 0);
        assert_eq!(ip, "2001:0db8:1234:5678");
    }

    // No peer, no XFF → "unknown".
    #[test]
    fn no_peer_no_xff_returns_unknown() {
        let ip = resolve_client_ip(None, None, 0);
        assert_eq!(ip, "unknown");
    }

    // Invalid XFF entry falls back to TCP peer.
    #[test]
    fn invalid_xff_entry_falls_back_to_peer() {
        let ip = resolve_client_ip(v4("1.2.3.4"), Some("not-an-ip"), 1);
        assert_eq!(ip, "1.2.3.4");
    }

    // Multi-header X-Forwarded-For lines are combined in arrival order (RFC 9110).
    #[test]
    fn multi_header_xff_combines_in_order() {
        let mut headers = axum::http::HeaderMap::new();
        headers.append("x-forwarded-for", "9.9.9.9".parse().unwrap());
        headers.append("x-forwarded-for", "1.2.3.4, 192.168.1.1".parse().unwrap());
        let combined = collect_xff_header(&headers);
        assert_eq!(
            resolve_client_ip(v4("127.0.0.1"), combined.as_deref(), 2),
            "1.2.3.4"
        );
        assert_eq!(
            resolve_client_ip(v4("127.0.0.1"), combined.as_deref(), 1),
            "192.168.1.1"
        );
    }

    // No peer, invalid XFF → "unknown".
    #[test]
    fn no_peer_invalid_xff_returns_unknown() {
        let ip = resolve_client_ip(None, Some("not-an-ip"), 1);
        assert_eq!(ip, "unknown");
    }
}
