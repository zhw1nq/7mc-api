use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use axum::http::{HeaderMap, HeaderValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedClientIp {
    pub client_ip: IpAddr,
    pub peer_ip: Option<IpAddr>,
}

pub fn resolve_client_ip(connect_ip: Option<IpAddr>, headers: &HeaderMap) -> ResolvedClientIp {
    let Some(peer) = connect_ip else {
        return ResolvedClientIp {
            client_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            peer_ip: None,
        };
    };

    if is_trusted_proxy_ip(peer)
        && let Some(forwarded) = extract_proxy_ip(headers)
    {
        return ResolvedClientIp {
            client_ip: forwarded,
            peer_ip: Some(peer),
        };
    }

    ResolvedClientIp {
        client_ip: peer,
        peer_ip: Some(peer),
    }
}

pub fn is_trusted_proxy_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => is_trusted_proxy_v6(v6),
    }
}

fn is_trusted_proxy_v6(v6: Ipv6Addr) -> bool {
    if v6.is_loopback() {
        return true;
    }
    let seg0 = v6.segments()[0];
    let is_ula = (seg0 & 0xfe00) == 0xfc00;
    let is_link_local = (seg0 & 0xffc0) == 0xfe80;
    is_ula || is_link_local
}

fn extract_proxy_ip(headers: &HeaderMap) -> Option<IpAddr> {
    if let Some(ip) = parse_header_ip(headers.get("cf-connecting-ip")) {
        return Some(ip);
    }
    if let Some(ip) = parse_header_ip(headers.get("x-real-ip")) {
        return Some(ip);
    }
    headers
        .get("x-forwarded-for")
        .and_then(|val| val.to_str().ok())
        .and_then(|raw| raw.split(',').next())
        .map(str::trim)
        .and_then(|s| s.parse::<IpAddr>().ok())
}

fn parse_header_ip(header: Option<&HeaderValue>) -> Option<IpAddr> {
    header
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .and_then(|s| s.parse::<IpAddr>().ok())
}

pub fn sanitize_log_header(header: Option<&HeaderValue>, max_len: usize) -> Option<String> {
    let raw = header.and_then(|v| v.to_str().ok())?;
    sanitize_log_str(raw, max_len)
}

pub fn sanitize_log_str(raw: &str, max_len: usize) -> Option<String> {
    let trimmed_raw = raw.trim();
    if trimmed_raw.is_empty() {
        return None;
    }
    let cleaned: String = trimmed_raw
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(max_len)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

pub fn mask_sensitive_query(query: Option<&str>) -> Option<String> {
    let raw = query?.trim();
    if raw.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for pair in raw.split('&') {
        if let Some((key, val)) = pair.split_once('=') {
            if is_sensitive_query_key(key) && !val.is_empty() {
                parts.push(format!("{key}=[REDACTED]"));
            } else {
                parts.push(pair.to_owned());
            }
        } else {
            parts.push(pair.to_owned());
        }
    }
    Some(parts.join("&"))
}

fn is_sensitive_query_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "token"
            | "access_token"
            | "refresh_token"
            | "id_token"
            | "key"
            | "api_key"
            | "apikey"
            | "secret"
            | "password"
            | "accepttoken"
            | "accept_token"
            | "authorization"
            | "code"
            | "sig"
    )
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderMap;

    use super::*;

    #[test]
    fn resolve_client_ip_prefers_proxy_headers_only_from_trusted_peers() {
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", "203.0.113.45".parse().unwrap());
        headers.insert("x-forwarded-for", "198.51.100.2, 10.0.0.1".parse().unwrap());

        let proxied = resolve_client_ip(Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), &headers);
        assert_eq!(
            proxied.client_ip,
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 45))
        );
        assert_eq!(proxied.peer_ip, Some(IpAddr::V4(Ipv4Addr::LOCALHOST)));

        let public_peer = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
        let direct = resolve_client_ip(Some(public_peer), &headers);
        assert_eq!(direct.client_ip, public_peer);
        assert_eq!(direct.peer_ip, Some(public_peer));
    }

    #[test]
    fn mask_sensitive_query_redacts_secrets_and_preserves_safe_params() {
        assert_eq!(
            mask_sensitive_query(Some("page=2&token=supersecret&api_key=abc&sort=asc")),
            Some(String::from(
                "page=2&token=[REDACTED]&api_key=[REDACTED]&sort=asc"
            ))
        );
        assert_eq!(mask_sensitive_query(None), None);
    }

    #[test]
    fn sanitize_log_str_and_header_strip_control_chars_and_truncate() {
        let sanitized_crlf = sanitize_log_str("Mozilla/5.0\r\nFAKE_LOG_LINE", 16).unwrap();
        assert!(!sanitized_crlf.contains('\r'));
        assert!(!sanitized_crlf.contains('\n'));
        assert_eq!(sanitized_crlf.chars().count(), 16);

        let header = HeaderValue::from_static("Mozilla/5.0\tAgent");
        let sanitized_tab = sanitize_log_header(Some(&header), 16).unwrap();
        assert!(!sanitized_tab.contains('\t'));
        assert_eq!(sanitized_tab, "Mozilla/5.0 Agen");
    }
}
