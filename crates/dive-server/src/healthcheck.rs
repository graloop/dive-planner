//! `dive-planner healthcheck`: asks the running server for `/api/health`.
//!
//! Standard library only (plain TCP + HTTP/1.1), so it works in a distroless
//! container that has no shell, curl or wget.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(3);

/// Where to reach a server configured to listen on `addr`: the same address,
/// except that a wildcard (`0.0.0.0`, `::`) or a host name becomes loopback.
pub fn target(addr: &str) -> Result<SocketAddr, String> {
    if let Ok(sa) = addr.parse::<SocketAddr>() {
        let ip = match sa.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            ip => ip,
        };
        return Ok(SocketAddr::new(ip, sa.port()));
    }
    let port = addr
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .ok_or_else(|| format!("cannot find a port in DIVE_PLANNER_ADDR={addr:?}"))?;
    Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port))
}

/// `GET /api/health` on the server configured to listen on `addr`; Ok when it
/// answers 200.
pub fn check(addr: &str) -> Result<(), String> {
    let target = target(addr)?;
    let mut stream = TcpStream::connect_timeout(&target, TIMEOUT)
        .map_err(|e| format!("cannot connect to {target}: {e}"))?;
    stream
        .set_read_timeout(Some(TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(TIMEOUT)))
        .map_err(|e| format!("socket error: {e}"))?;
    let request =
        format!("GET /api/health HTTP/1.1\r\nHost: {target}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("cannot send the request to {target}: {e}"))?;
    // The status line is all we need; it arrives in the first packet.
    let mut buf = [0u8; 512];
    let mut len = 0;
    while len < buf.len() && !buf[..len].contains(&b'\n') {
        match stream.read(&mut buf[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) => return Err(format!("no answer from {target}: {e}")),
        }
    }
    let head = String::from_utf8_lossy(&buf[..len]);
    let status_line = head.lines().next().unwrap_or("").trim();
    match status_line.split_whitespace().nth(1) {
        Some("200") => Ok(()),
        _ if status_line.is_empty() => Err(format!("empty answer from {target}")),
        _ => Err(format!("{target} answered {status_line:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        let t = |a: &str| target(a).unwrap().to_string();
        assert_eq!(t("0.0.0.0:8080"), "127.0.0.1:8080");
        assert_eq!(t("[::]:9000"), "[::1]:9000");
        assert_eq!(t("192.168.1.5:80"), "192.168.1.5:80");
        assert_eq!(t("[::1]:8080"), "[::1]:8080");
        assert_eq!(t("localhost:8081"), "127.0.0.1:8081");
        assert!(target("nonsense").is_err());
    }
}
