use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::HOST;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::infra::config::{DomainSettings, normalize_domain_host};
use crate::web::client_ip::{is_trusted_proxy_ip, resolve_client_ip, sanitize_log_str};
use crate::web::error::AppError;

pub async fn domain_guard_middleware(
    State(domains): State<DomainSettings>,
    req: Request,
    next: Next,
) -> Response {
    let connect_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    let ips = resolve_client_ip(connect_ip, req.headers());
    let requested_host = resolve_request_host(&req, connect_ip);
    let path = req.uri().path();

    let allowed = requested_host
        .as_deref()
        .is_some_and(|host| is_domain_allowed(&domains, path, host));

    if !allowed {
        let client_ip = ips.client_ip;
        let peer_ip = ips
            .peer_ip
            .filter(|peer| *peer != client_ip)
            .map(|ip| ip.to_string());
        let logged_host = raw_host_for_log(&req, connect_ip);
        let method = req.method().clone();
        let req_path = path.to_owned();
        tracing::warn!(
            target: "http",
            %client_ip,
            peer_ip = peer_ip.as_deref(),
            host = logged_host.as_deref(),
            status = 403,
            "{method} {req_path} -> 403 (forbidden domain)"
        );
        return AppError::Forbidden(String::from("Forbidden domain")).into_response();
    }

    next.run(req).await
}

pub fn is_domain_allowed(domains: &DomainSettings, path: &str, host: &str) -> bool {
    if is_path_segment_match(path, "/ws/cs2") {
        return domains.websocket.iter().any(|allowed| allowed == host);
    }
    if is_path_segment_match(path, "/v2") {
        return domains.public.iter().any(|allowed| allowed == host);
    }
    if is_path_segment_match(path, "/internal") {
        return domains.internal.iter().any(|allowed| allowed == host);
    }
    if is_path_segment_match(path, "/server") {
        return domains.server.iter().any(|allowed| allowed == host);
    }
    domains.contains_api_domain(host)
}

fn is_path_segment_match(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn resolve_request_host(req: &Request, connect_ip: Option<IpAddr>) -> Option<String> {
    if connect_ip.is_some_and(is_trusted_proxy_ip)
        && let Some(forwarded) = req
            .headers()
            .get("x-forwarded-host")
            .and_then(|val| val.to_str().ok())
            .and_then(|raw| raw.split(',').next())
            .and_then(normalize_domain_host)
    {
        return Some(forwarded);
    }

    if let Some(header_host) = req
        .headers()
        .get(HOST)
        .and_then(|val| val.to_str().ok())
        .and_then(normalize_domain_host)
    {
        return Some(header_host);
    }

    req.uri().host().and_then(normalize_domain_host)
}

fn raw_host_for_log(req: &Request, connect_ip: Option<IpAddr>) -> Option<String> {
    if connect_ip.is_some_and(is_trusted_proxy_ip)
        && let Some(raw_forwarded) = req
            .headers()
            .get("x-forwarded-host")
            .and_then(|val| val.to_str().ok())
            .and_then(|raw| raw.split(',').next())
            .and_then(|raw| sanitize_log_str(raw, 128))
    {
        return Some(raw_forwarded);
    }

    if let Some(raw_host) = req
        .headers()
        .get(HOST)
        .and_then(|val| val.to_str().ok())
        .and_then(|raw| sanitize_log_str(raw, 128))
    {
        return Some(raw_host);
    }

    req.uri().host().and_then(|raw| sanitize_log_str(raw, 128))
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use axum::body::Body;
    use axum::http::Request as HttpRequest;

    use super::*;

    fn test_domains() -> DomainSettings {
        DomainSettings {
            public: vec![String::from("api.vhming.com")],
            internal: vec![String::from("internal.vhming.com")],
            server: vec![String::from("server.vhming.com")],
            websocket: vec![String::from("ws.vhming.com")],
        }
    }

    #[test]
    fn domain_matching_isolates_modes_and_websocket() {
        let domains = test_domains();

        assert!(is_domain_allowed(&domains, "/v2/health", "api.vhming.com"));
        assert!(!is_domain_allowed(
            &domains,
            "/v2/health",
            "internal.vhming.com"
        ));
        assert!(!is_domain_allowed(&domains, "/v2/health", "ws.vhming.com"));

        assert!(is_domain_allowed(
            &domains,
            "/internal/servers",
            "internal.vhming.com"
        ));
        assert!(!is_domain_allowed(
            &domains,
            "/internal/servers",
            "server.vhming.com"
        ));

        assert!(is_domain_allowed(
            &domains,
            "/server/admins/check",
            "server.vhming.com"
        ));
        assert!(!is_domain_allowed(
            &domains,
            "/server/admins/check",
            "api.vhming.com"
        ));

        assert!(is_domain_allowed(&domains, "/ws/cs2", "ws.vhming.com"));
        assert!(is_domain_allowed(
            &domains,
            "/ws/cs2/?EIO=4",
            "ws.vhming.com"
        ));
        assert!(!is_domain_allowed(&domains, "/ws/cs2", "server.vhming.com"));
        assert!(!is_domain_allowed(&domains, "/ws/cs2", "api.vhming.com"));

        assert!(is_domain_allowed(&domains, "/", "api.vhming.com"));
        assert!(is_domain_allowed(&domains, "/docs", "internal.vhming.com"));
        assert!(!is_domain_allowed(&domains, "/docs", "ws.vhming.com"));
        assert!(!is_domain_allowed(&domains, "/v2/health", "103.1.2.3"));
    }

    #[test]
    fn resolve_request_host_normalizes_ports_and_respects_trusted_proxies() {
        let req = HttpRequest::builder()
            .header("host", "internal-upstream:41828")
            .header("x-forwarded-host", "API.VHMING.COM:443, proxy.local")
            .body(Body::empty())
            .unwrap();

        let trusted = resolve_request_host(&req, Some(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert_eq!(trusted.as_deref(), Some("api.vhming.com"));

        let untrusted = resolve_request_host(&req, Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 5))));
        assert_eq!(untrusted.as_deref(), Some("internal-upstream"));
    }

    #[test]
    fn normalize_domain_host_rejects_malformed_and_handles_ipv6() {
        assert_eq!(
            normalize_domain_host("Api.Vhming.COM:443"),
            Some(String::from("api.vhming.com"))
        );
        assert_eq!(
            normalize_domain_host("[::1]:41828"),
            Some(String::from("::1"))
        );
        assert_eq!(normalize_domain_host("api.vhming.com/evil"), None);
        assert_eq!(normalize_domain_host("evil@api.vhming.com"), None);
        assert_eq!(normalize_domain_host("*.vhming.com"), None);
    }
}
