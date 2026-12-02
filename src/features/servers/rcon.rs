use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, lookup_host};
use tokio::time::timeout;

const SERVERDATA_RESPONSE_VALUE: i32 = 0;
const SERVERDATA_EXECCOMMAND: i32 = 2;
const SERVERDATA_AUTH_RESPONSE: i32 = 2;
const SERVERDATA_AUTH: i32 = 3;

const REQ_ID_AUTH: i32 = 1001;
const REQ_ID_CMD: i32 = 1002;
const REQ_ID_SENTINEL: i32 = 1003;

const MIN_RCON_PACKET_SIZE: i32 = 10;
const MAX_RCON_PACKET_SIZE: i32 = 65_536;
const MAX_RCON_BODY_BYTES: usize = 4096;
const MAX_RCON_RESPONSE_BYTES: usize = 262_144;
const MAX_RCON_PACKETS_PER_PHASE: usize = 64;
const RCON_TIMEOUT_MS: u64 = 5000;

#[derive(Debug)]
pub enum RconError {
    BlockedTarget,
    DnsLookupFailed,
    Timeout,
    ConnectionFailed,
    AuthFailed,
    InvalidPacket,
    CommandTooLarge,
}

fn is_allowed_ipv4(v4: Ipv4Addr) -> bool {
    let octets = v4.octets();
    let is_cgnat = octets[0] == 100 && (64..=127).contains(&octets[1]);
    let is_zero_net = octets[0] == 0;
    let is_benchmark = octets[0] == 198 && (octets[1] == 18 || octets[1] == 19);
    let is_ietf_protocol = octets[0] == 192 && octets[1] == 0 && octets[2] == 0;
    let is_6to4_relay = octets[0] == 192 && octets[1] == 88 && octets[2] == 99;
    let is_reserved = octets[0] >= 240;

    !v4.is_private()
        && !v4.is_loopback()
        && !v4.is_unspecified()
        && !v4.is_link_local()
        && !v4.is_multicast()
        && !v4.is_broadcast()
        && !v4.is_documentation()
        && !is_cgnat
        && !is_zero_net
        && !is_benchmark
        && !is_ietf_protocol
        && !is_6to4_relay
        && !is_reserved
}

pub fn is_allowed_rcon_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_allowed_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped_v4) = v6.to_ipv4_mapped() {
                return is_allowed_ipv4(mapped_v4);
            }
            if let Some(compat_v4) = extract_ipv4_compatible(v6) {
                return is_allowed_ipv4(compat_v4);
            }
            let seg = v6.segments();
            let is_ula = (seg[0] & 0xfe00) == 0xfc00;
            let is_unicast_link_local = (seg[0] & 0xffc0) == 0xfe80;
            let is_site_local = (seg[0] & 0xffc0) == 0xfec0;
            let is_nat64 = seg[0] == 0x0064
                && seg[1] == 0xff9b
                && ((seg[2] == 0 && seg[3] == 0) || seg[2] == 0x0001);
            let is_6to4 = seg[0] == 0x2002;
            let is_teredo = seg[0] == 0x2001 && seg[1] == 0x0000;
            let is_doc = seg[0] == 0x2001 && seg[1] == 0x0db8;

            !v6.is_loopback()
                && !v6.is_unspecified()
                && !v6.is_multicast()
                && !is_ula
                && !is_unicast_link_local
                && !is_site_local
                && !is_nat64
                && !is_6to4
                && !is_teredo
                && !is_doc
        }
    }
}

fn extract_ipv4_compatible(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    let seg = v6.segments();
    if seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0 {
        let octets = v6.octets();
        if octets[12] == 0 && octets[13] == 0 && octets[14] == 0 && octets[15] <= 1 {
            return None;
        }
        return Some(Ipv4Addr::new(
            octets[12], octets[13], octets[14], octets[15],
        ));
    }
    None
}

pub fn encode_rcon_packet(id: i32, packet_type: i32, body: &str) -> Result<Vec<u8>, RconError> {
    let body_bytes = body.as_bytes();
    if body_bytes.len() > MAX_RCON_BODY_BYTES || body_bytes.contains(&0) {
        return Err(RconError::CommandTooLarge);
    }
    let body_len_i32 = i32::try_from(body_bytes.len()).map_err(|_| RconError::CommandTooLarge)?;
    let size = 4 + 4 + body_len_i32 + 2;
    let total_len = usize::try_from(size + 4).map_err(|_| RconError::CommandTooLarge)?;
    let mut buf = Vec::with_capacity(total_len);
    buf.extend_from_slice(&size.to_le_bytes());
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&packet_type.to_le_bytes());
    buf.extend_from_slice(body_bytes);
    buf.push(0);
    buf.push(0);
    Ok(buf)
}

async fn read_rcon_packet<R>(reader: &mut R) -> Result<(i32, i32, String), RconError>
where
    R: AsyncReadExt + Unpin,
{
    let mut len_buf = [0_u8; 4];
    reader
        .read_exact(&mut len_buf)
        .await
        .map_err(|_| RconError::ConnectionFailed)?;
    let size = i32::from_le_bytes(len_buf);
    if !(MIN_RCON_PACKET_SIZE..=MAX_RCON_PACKET_SIZE).contains(&size) {
        return Err(RconError::InvalidPacket);
    }

    let payload_len = usize::try_from(size).map_err(|_| RconError::InvalidPacket)?;
    let mut payload = vec![0_u8; payload_len];
    reader
        .read_exact(&mut payload)
        .await
        .map_err(|_| RconError::ConnectionFailed)?;

    let id = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let packet_type = i32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let body_end = payload_len - 2;
    let raw_body = &payload[8..body_end];
    let null_pos = raw_body
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(raw_body.len());
    let body = String::from_utf8_lossy(&raw_body[..null_pos]).into_owned();
    Ok((id, packet_type, body))
}

async fn resolve_safe_addrs(host: &str, port: u16) -> Result<Vec<SocketAddr>, RconError> {
    if let Ok(ip) = host.trim().parse::<IpAddr>() {
        if !is_allowed_rcon_ip(ip) {
            return Err(RconError::BlockedTarget);
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }

    let resolved = lookup_host((host.trim(), port))
        .await
        .map_err(|_| RconError::DnsLookupFailed)?;
    let mut addrs = Vec::new();
    for addr in resolved {
        if !is_allowed_rcon_ip(addr.ip()) {
            return Err(RconError::BlockedTarget);
        }
        addrs.push(addr);
    }
    if addrs.is_empty() {
        return Err(RconError::DnsLookupFailed);
    }
    Ok(addrs)
}

pub async fn execute_rcon_command(
    host: &str,
    port: u16,
    password_plain: &str,
    command: &str,
) -> Result<String, RconError> {
    let deadline = Duration::from_millis(RCON_TIMEOUT_MS);
    timeout(deadline, async {
        let addrs = resolve_safe_addrs(host, port).await?;
        execute_on_addrs(&addrs, password_plain, command).await
    })
    .await
    .map_err(|_| RconError::Timeout)?
}

async fn execute_on_addrs(
    addrs: &[SocketAddr],
    password_plain: &str,
    command: &str,
) -> Result<String, RconError> {
    let mut stream = TcpStream::connect(addrs)
        .await
        .map_err(|_| RconError::ConnectionFailed)?;

    let auth_packet = encode_rcon_packet(REQ_ID_AUTH, SERVERDATA_AUTH, password_plain)?;
    stream
        .write_all(&auth_packet)
        .await
        .map_err(|_| RconError::ConnectionFailed)?;
    stream
        .flush()
        .await
        .map_err(|_| RconError::ConnectionFailed)?;

    let mut auth_packets = 0_usize;
    loop {
        if auth_packets >= MAX_RCON_PACKETS_PER_PHASE {
            return Err(RconError::InvalidPacket);
        }
        auth_packets += 1;

        let (id, packet_type, _body) = read_rcon_packet(&mut stream).await?;
        if id == -1 {
            return Err(RconError::AuthFailed);
        }
        if id == REQ_ID_AUTH && packet_type == SERVERDATA_AUTH_RESPONSE {
            break;
        }
        if packet_type != SERVERDATA_RESPONSE_VALUE {
            return Err(RconError::InvalidPacket);
        }
    }

    let cmd_packet = encode_rcon_packet(REQ_ID_CMD, SERVERDATA_EXECCOMMAND, command)?;
    let sentinel_packet = encode_rcon_packet(REQ_ID_SENTINEL, SERVERDATA_RESPONSE_VALUE, "")?;
    stream
        .write_all(&cmd_packet)
        .await
        .map_err(|_| RconError::ConnectionFailed)?;
    stream
        .write_all(&sentinel_packet)
        .await
        .map_err(|_| RconError::ConnectionFailed)?;
    stream
        .flush()
        .await
        .map_err(|_| RconError::ConnectionFailed)?;

    let mut response_output = String::new();
    let mut read_packets = 0_usize;
    let mut received_cmd_packet = false;
    loop {
        if read_packets >= MAX_RCON_PACKETS_PER_PHASE {
            return Err(RconError::InvalidPacket);
        }
        read_packets += 1;

        let (id, _packet_type, body) = match read_rcon_packet(&mut stream).await {
            Ok(packet) => packet,
            Err(RconError::ConnectionFailed) if received_cmd_packet => break,
            Err(err) => return Err(err),
        };
        if id == REQ_ID_SENTINEL {
            break;
        }
        if id == REQ_ID_CMD {
            received_cmd_packet = true;
            if response_output.len().saturating_add(body.len()) > MAX_RCON_RESPONSE_BYTES {
                return Err(RconError::InvalidPacket);
            }
            response_output.push_str(&body);
        }
    }

    Ok(response_output.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn allowed_rcon_ip_blocks_private_cgnat_ula_loopback_link_local_and_special() {
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::UNSPECIFIED)));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(
            172, 16, 0, 1
        ))));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(
            192, 168, 1, 1
        ))));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(
            100, 64, 0, 1
        ))));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(
            169, 254, 169, 254
        ))));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(0, 1, 2, 3))));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(
            198, 18, 0, 1
        ))));
        assert!(!is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(240, 0, 0, 1))));
        assert!(!is_allowed_rcon_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(!is_allowed_rcon_ip(IpAddr::V6(
            "::ffff:127.0.0.1".parse().unwrap()
        )));
        assert!(!is_allowed_rcon_ip(IpAddr::V6(
            "::ffff:10.0.0.1".parse().unwrap()
        )));
        assert!(!is_allowed_rcon_ip(IpAddr::V6("fe80::1".parse().unwrap())));
        assert!(!is_allowed_rcon_ip(IpAddr::V6("fc00::1".parse().unwrap())));
        assert!(!is_allowed_rcon_ip(IpAddr::V6("fd12::1".parse().unwrap())));
        assert!(!is_allowed_rcon_ip(IpAddr::V6(
            "64:ff9b::103.120.45.10".parse().unwrap()
        )));
        assert!(is_allowed_rcon_ip(IpAddr::V4(Ipv4Addr::new(
            103, 120, 45, 10
        ))));
        assert!(is_allowed_rcon_ip(IpAddr::V6(
            "2606:4700:4700::1111".parse().unwrap()
        )));
    }

    #[tokio::test]
    async fn read_rcon_packet_rejects_malformed_or_oversized_frames() {
        let bad_small = 4_i32.to_le_bytes();
        let mut cursor = std::io::Cursor::new(bad_small);
        assert!(matches!(
            read_rcon_packet(&mut cursor).await,
            Err(RconError::InvalidPacket)
        ));

        let bad_huge = (MAX_RCON_PACKET_SIZE + 1).to_le_bytes();
        let mut cursor_huge = std::io::Cursor::new(bad_huge);
        assert!(matches!(
            read_rcon_packet(&mut cursor_huge).await,
            Err(RconError::InvalidPacket)
        ));
    }

    #[tokio::test]
    async fn rcon_handshake_handles_auth_mirror_and_multi_packet_response() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (id, ptype, pass) = read_rcon_packet(&mut socket).await.unwrap();
            assert_eq!(ptype, SERVERDATA_AUTH);
            assert_eq!(pass, "secret-rcon");

            let mirror = encode_rcon_packet(id, SERVERDATA_RESPONSE_VALUE, "").unwrap();
            let auth_ok = encode_rcon_packet(id, SERVERDATA_AUTH_RESPONSE, "").unwrap();
            socket.write_all(&mirror).await.unwrap();
            socket.write_all(&auth_ok).await.unwrap();

            let (cmd_id, cmd_type, cmd) = read_rcon_packet(&mut socket).await.unwrap();
            assert_eq!(cmd_type, SERVERDATA_EXECCOMMAND);
            assert_eq!(cmd, "status");

            let (sentinel_id, sentinel_type, sentinel_body) =
                read_rcon_packet(&mut socket).await.unwrap();
            assert_eq!(sentinel_type, SERVERDATA_RESPONSE_VALUE);
            assert_eq!(sentinel_body, "");

            let part1 =
                encode_rcon_packet(cmd_id, SERVERDATA_RESPONSE_VALUE, "hostname: 7MC\n").unwrap();
            let part2 =
                encode_rcon_packet(cmd_id, SERVERDATA_RESPONSE_VALUE, "players: 10/10\n").unwrap();
            let sentinel_ack =
                encode_rcon_packet(sentinel_id, SERVERDATA_RESPONSE_VALUE, "").unwrap();
            socket.write_all(&part1).await.unwrap();
            socket.write_all(&part2).await.unwrap();
            socket.write_all(&sentinel_ack).await.unwrap();
        });

        let out = execute_on_addrs(&[addr], "secret-rcon", "status")
            .await
            .unwrap();
        assert_eq!(out, "hostname: 7MC\nplayers: 10/10");
    }

    #[tokio::test]
    async fn rcon_handshake_rejects_bad_password() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (_id, _ptype, _pass) = read_rcon_packet(&mut socket).await.unwrap();
            let auth_fail = encode_rcon_packet(-1, SERVERDATA_AUTH_RESPONSE, "").unwrap();
            socket.write_all(&auth_fail).await.unwrap();
        });

        let err = execute_on_addrs(&[addr], "wrong", "status")
            .await
            .unwrap_err();
        assert!(matches!(err, RconError::AuthFailed));
    }
}
