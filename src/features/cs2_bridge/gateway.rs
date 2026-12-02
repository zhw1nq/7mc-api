use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use socketioxide::SocketIo;
use socketioxide::extract::{AckSender, SocketRef, TryData};
use socketioxide::handler::ConnectHandler;
use socketioxide::layer::SocketIoLayer;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::features::cs2_bridge::dto::{
    BridgeErrorResponse, ConnectAuthPayload, IdentifiedResponse, ServerCatalogResponse,
    parse_identify_payload, parse_server_info_payload, parse_server_score_payload,
};
use crate::features::cs2_bridge::service::Cs2BridgeService;
use crate::web::error::AppError;

const BRIDGE_WS_PATH: &str = "/ws/cs2";
const MAX_SOCKET_PAYLOAD_BYTES: u64 = 256 * 1024;
const MAX_WS_MESSAGE_BYTES: usize = 256 * 1024;
const MAX_SOCKET_BUFFER_PACKETS: usize = 2048;
const CONNECT_TIMEOUT_SECS: u64 = 5;
const REAPER_INTERVAL_SECS: u64 = 5;

#[derive(Debug)]
struct BridgeAuthRejected;

impl fmt::Display for BridgeAuthRejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Unauthorized CS2 telemetry connection")
    }
}

pub fn build_gateway(service: Cs2BridgeService) -> (SocketIoLayer, SocketIo) {
    let (layer, io) = SocketIo::builder()
        .req_path(BRIDGE_WS_PATH)
        .max_payload(MAX_SOCKET_PAYLOAD_BYTES)
        .ws_max_message_size(MAX_WS_MESSAGE_BYTES)
        .ws_max_frame_size(MAX_WS_MESSAGE_BYTES)
        .max_buffer_size(MAX_SOCKET_BUFFER_PACKETS)
        .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .ping_interval(Duration::from_secs(25))
        .ping_timeout(Duration::from_secs(20))
        .build_layer();

    let auth_svc = service.clone();
    let connect_svc = service;

    let auth_middleware =
        async move |socket: SocketRef, TryData(auth): TryData<ConnectAuthPayload>| {
            let peer_ip = extract_peer_ip(socket.req_parts());
            if auth_svc.is_ip_banned(peer_ip).await {
                tracing::warn!(
                    socket_id = %socket.id,
                    peer_ip = %peer_ip,
                    "CS2 WebSocket connection blocked: IP temporarily banned"
                );
                return Err(BridgeAuthRejected);
            }
            let primary_key = extract_header(&socket.req_parts().headers, "x-telemetry-key");
            let secondary_key = extract_secondary_key(&socket, auth.ok().as_ref());
            if !auth_svc.verify_primary_key(primary_key.as_deref())
                || !auth_svc.verify_secondary_key(secondary_key.as_deref())
            {
                auth_svc.record_auth_failure(peer_ip).await;
                tracing::warn!(
                    socket_id = %socket.id,
                    peer_ip = %peer_ip,
                    "CS2 WebSocket connection rejected: invalid or missing telemetry handshake credentials"
                );
                return Err(BridgeAuthRejected);
            }
            Ok(())
        };

    let on_connect = async move |socket: SocketRef| {
        tracing::info!(socket_id = %socket.id, "CS2 telemetry client connected");
        register_catalog_handler(&socket, connect_svc.clone());
        register_identify_handler(&socket, connect_svc.clone());
        register_info_handler(&socket, connect_svc.clone());
        register_score_handler(&socket, connect_svc.clone());
        register_disconnect_handler(&socket, connect_svc.clone());
    };

    io.ns("/", on_connect.with(auth_middleware));
    tracing::info!(
        path = BRIDGE_WS_PATH,
        "CS2 WebSocket Telemetry Gateway initialized"
    );
    (layer, io)
}

fn register_catalog_handler(socket: &SocketRef, service: Cs2BridgeService) {
    socket.on(
        "server:catalog",
        async move |socket: SocketRef, ack: AckSender| match service.get_all_catalog().await {
            Ok(servers) => {
                tracing::info!(
                    socket_id = %socket.id,
                    count = servers.len(),
                    "CS2 telemetry client requested server catalog"
                );
                let response = ServerCatalogResponse {
                    event: "server:catalog",
                    servers,
                };
                let _ = socket.emit("server:catalog", &response);
                let _ = ack.send(&response);
            }
            Err(err) => {
                tracing::error!(socket_id = %socket.id, error = %err, "Catalog lookup failed");
                let _ = socket.emit(
                    "error",
                    &BridgeErrorResponse {
                        message: "Failed to load server catalog",
                    },
                );
            }
        },
    );
}

fn register_identify_handler(socket: &SocketRef, service: Cs2BridgeService) {
    socket.on(
        "server:identify",
        async move |socket: SocketRef, TryData(raw): TryData<Value>, ack: AckSender| {
            let peer_ip = extract_peer_ip(socket.req_parts());
            let Ok(value) = raw else {
                service.record_auth_failure(peer_ip).await;
                reject_handshake(
                    &socket,
                    "Missing or invalid required handshake parameters: hostname, address, port",
                );
                return;
            };
            let Ok(parsed) = parse_identify_payload(value) else {
                service.record_auth_failure(peer_ip).await;
                reject_handshake(
                    &socket,
                    "Missing or invalid required handshake parameters: hostname, address, port",
                );
                return;
            };

            if !service.verify_accept_token(parsed.accept_token.as_deref()) {
                service.record_auth_failure(peer_ip).await;
                tracing::warn!(
                    socket_id = %socket.id,
                    peer_ip = %peer_ip,
                    "CS2 handshake rejected: invalid telemetry accept token"
                );
                reject_handshake(&socket, "Handshake rejected");
                return;
            }

            let found = match service
                .find_server_by_catalog(&parsed.hostname, &parsed.address, parsed.port)
                .await
            {
                Ok(server) => server,
                Err(err) => {
                    tracing::error!(socket_id = %socket.id, error = %err, "Database lookup failed during identify");
                    reject_handshake(&socket, "Server catalog lookup failed");
                    return;
                }
            };

            let Some((server_id, server_name)) = found else {
                service.record_auth_failure(peer_ip).await;
                tracing::warn!(
                    socket_id = %socket.id,
                    peer_ip = %peer_ip,
                    hostname = %parsed.hostname,
                    address = %parsed.address,
                    port = parsed.port,
                    "CS2 handshake rejected: server not registered in catalog"
                );
                reject_handshake(&socket, "Server not registered in catalog");
                return;
            };

            if let Err(err) = service.bind_socket(socket.id, server_id.clone()).await {
                service.record_auth_failure(peer_ip).await;
                tracing::warn!(
                    socket_id = %socket.id,
                    peer_ip = %peer_ip,
                    server_id = %server_id,
                    error = err,
                    "CS2 socket attempted to re-identify as a different server"
                );
                reject_handshake(&socket, err);
                return;
            }

            tracing::info!(
                socket_id = %socket.id,
                server_id = %server_id,
                server_name = %server_name,
                "CS2 handshake verified with database"
            );

            if let Err(err) = service.set_server_starting(&server_id).await {
                tracing::warn!(socket_id = %socket.id, server_id = %server_id, error = %err, "Failed to write starting state");
            }

            let response = IdentifiedResponse {
                event: "identified",
                s_id: server_id,
                status: "starting",
            };
            let _ = socket.emit("identified", &response);
            let _ = ack.send(&response);
        },
    );
}

fn register_info_handler(socket: &SocketRef, service: Cs2BridgeService) {
    socket.on(
        "server:info",
        async move |socket: SocketRef, TryData(raw): TryData<Value>| {
            let peer_ip = extract_peer_ip(socket.req_parts());
            let Ok(value) = raw else {
                handle_bad_telemetry(&socket, &service, peer_ip).await;
                return;
            };
            let Ok(parsed) = parse_server_info_payload(value) else {
                handle_bad_telemetry(&socket, &service, peer_ip).await;
                return;
            };
            let Some(server_id) = service
                .resolve_target_server_id(socket.id, parsed.s_id.as_deref())
                .await
            else {
                handle_bad_telemetry(&socket, &service, peer_ip).await;
                return;
            };
            if let Err(err) = service.set_server_info(&server_id, &parsed).await {
                tracing::warn!(server_id = %server_id, error = %err, "Failed to update CS2 server info");
            }
        },
    );
}

fn register_score_handler(socket: &SocketRef, service: Cs2BridgeService) {
    socket.on(
        "server:score",
        async move |socket: SocketRef, TryData(raw): TryData<Value>| {
            let peer_ip = extract_peer_ip(socket.req_parts());
            let Ok(value) = raw else {
                handle_bad_telemetry(&socket, &service, peer_ip).await;
                return;
            };
            let Ok(parsed) = parse_server_score_payload(value) else {
                handle_bad_telemetry(&socket, &service, peer_ip).await;
                return;
            };
            let Some(server_id) = service
                .resolve_target_server_id(socket.id, parsed.s_id.as_deref())
                .await
            else {
                handle_bad_telemetry(&socket, &service, peer_ip).await;
                return;
            };
            if let Err(err) = service.set_server_score(&server_id, &parsed).await {
                tracing::warn!(server_id = %server_id, error = %err, "Failed to update CS2 server score");
            }
        },
    );
}

fn register_disconnect_handler(socket: &SocketRef, service: Cs2BridgeService) {
    socket.on_disconnect(async move |socket: SocketRef| {
        if let Some(server_id) = service.unbind_socket(socket.id).await {
            tracing::info!(socket_id = %socket.id, server_id = %server_id, "CS2 telemetry client disconnected");
        }
    });
}

pub fn spawn_reaper(
    service: Cs2BridgeService,
    mut shutdown_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(REAPER_INTERVAL_SECS)) => {
                    if let Err(err) = service.reap_expired_servers().await {
                        tracing::debug!(error = %err, "CS2 bridge reaper tick skipped");
                    }
                }
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
            }
        }
    })
}

pub async fn http_guard_middleware(
    State(service): State<Cs2BridgeService>,
    req: Request,
    next: Next,
) -> Response {
    if !is_bridge_path(req.uri().path()) {
        return next.run(req).await;
    }

    let peer_ip = extract_peer_ip_from_request(&req);
    if service.is_ip_banned(peer_ip).await {
        return AppError::Forbidden(String::from("Temporarily banned")).into_response();
    }

    let primary_key = extract_header(req.headers(), "x-telemetry-key");
    if !service.verify_primary_key(primary_key.as_deref()) {
        service.record_auth_failure(peer_ip).await;
        return AppError::Unauthorized(String::from("Invalid or missing telemetry key"))
            .into_response();
    }

    if primary_key.is_none()
        && !has_engineio_sid(req.uri().query())
        && !service.allow_preauth_handshake(peer_ip).await
    {
        return AppError::TooManyRequests(String::from("Too many unauthenticated handshakes"))
            .into_response();
    }

    next.run(req).await
}

fn is_bridge_path(path: &str) -> bool {
    path.strip_prefix(BRIDGE_WS_PATH)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

async fn handle_bad_telemetry(socket: &SocketRef, service: &Cs2BridgeService, peer_ip: IpAddr) {
    if service.record_bad_packet(socket.id, peer_ip).await {
        tracing::warn!(
            socket_id = %socket.id,
            peer_ip = %peer_ip,
            "Disconnecting abusive socket after repeated malformed or unidentified packets"
        );
        reject_handshake(socket, "Too many invalid telemetry packets");
    }
}

fn reject_handshake(socket: &SocketRef, message: &'static str) {
    let _ = socket.emit("error", &BridgeErrorResponse { message });
    let _ = socket.clone().disconnect();
}

fn extract_peer_ip(parts: &Parts) -> IpAddr {
    let connect_ip = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    resolve_effective_ip(connect_ip, &parts.headers)
}

fn extract_peer_ip_from_request(req: &Request) -> IpAddr {
    let connect_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    resolve_effective_ip(connect_ip, req.headers())
}

fn resolve_effective_ip(connect_ip: Option<IpAddr>, headers: &HeaderMap) -> IpAddr {
    if let Some(ip) = connect_ip {
        if ip.is_loopback()
            && let Some(real_ip) = headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<IpAddr>().ok())
        {
            return real_ip;
        }
        return ip;
    }
    IpAddr::V4(Ipv4Addr::LOCALHOST)
}

fn has_engineio_sid(query: Option<&str>) -> bool {
    let Some(raw) = query else {
        return false;
    };
    raw.split('&').any(|pair| pair.starts_with("sid="))
}

fn extract_header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|val| val.to_str().ok())
        .map(str::trim)
        .filter(|val| !val.is_empty())
        .map(ToOwned::to_owned)
}

fn extract_secondary_key(socket: &SocketRef, auth: Option<&ConnectAuthPayload>) -> Option<String> {
    if let Some(header_val) =
        extract_header(&socket.req_parts().headers, "x-telemetry-secondary-key")
    {
        return Some(header_val);
    }

    auth.and_then(|payload| payload.secondary_key.as_deref())
        .map(str::trim)
        .filter(|val| !val.is_empty())
        .map(ToOwned::to_owned)
}
