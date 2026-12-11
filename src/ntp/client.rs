//! UDP SNTP client (RFC 4330) with strict validation and anti-spoofing checks.

use std::net::{ToSocketAddrs, UdpSocket};
use std::time::{Duration, SystemTime};

use crate::ntp::packet::{self, ClockAdjustment, PacketError};

/// Default NTP UDP port.
pub const DEFAULT_NTP_PORT: u16 = packet::NTP_PORT;
/// Default per-query socket timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(2);
/// Offsets larger than one day are rejected as implausible.
pub const MAX_PLAUSIBLE_OFFSET_MS: f64 = 86_400_000.0;

/// A resolved NTP endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSpec {
    pub host: String,
    pub port: u16,
}

impl ServerSpec {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            host: host.into(),
            port,
        }
    }

    /// Human-readable endpoint (`host` when the port is the default).
    pub fn display(&self) -> String {
        if self.port == DEFAULT_NTP_PORT {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

/// Why a server specification could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerSpecError {
    #[error("server address is empty")]
    Empty,
    #[error("invalid port (must be 1-65535)")]
    InvalidPort,
    #[error("invalid host '{0}'")]
    InvalidHost(String),
}

fn parse_port(text: &str) -> Result<u16, ServerSpecError> {
    match text.parse::<u16>() {
        Ok(0) | Err(_) => Err(ServerSpecError::InvalidPort),
        Ok(port) => Ok(port),
    }
}

fn validate_host(host: &str) -> Result<(), ServerSpecError> {
    if host.is_empty() {
        return Err(ServerSpecError::InvalidHost(String::new()));
    }
    if host.contains(':') {
        // A colon means this must be a literal IPv6 address.
        host.parse::<std::net::Ipv6Addr>()
            .map_err(|_| ServerSpecError::InvalidHost(host.to_string()))?;
        return Ok(());
    }
    let valid = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if valid {
        Ok(())
    } else {
        Err(ServerSpecError::InvalidHost(host.to_string()))
    }
}

/// Parse `hostname`, `hostname:port`, `ip`, `[ipv6]` or `[ipv6]:port`.
pub fn parse_server_spec(input: &str) -> Result<ServerSpec, ServerSpecError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ServerSpecError::Empty);
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, tail) = rest
            .split_once(']')
            .ok_or_else(|| ServerSpecError::InvalidHost(trimmed.to_string()))?;
        host.parse::<std::net::Ipv6Addr>()
            .map_err(|_| ServerSpecError::InvalidHost(host.to_string()))?;
        let port = if tail.is_empty() {
            DEFAULT_NTP_PORT
        } else if let Some(port_text) = tail.strip_prefix(':') {
            parse_port(port_text)?
        } else {
            return Err(ServerSpecError::InvalidHost(trimmed.to_string()));
        };
        return Ok(ServerSpec {
            host: host.to_string(),
            port,
        });
    }
    match trimmed.rsplit_once(':') {
        Some((host, port_text))
            if !host.contains(':')
                && !port_text.is_empty()
                && port_text.chars().all(|c| c.is_ascii_digit()) =>
        {
            validate_host(host)?;
            Ok(ServerSpec {
                host: host.to_string(),
                port: parse_port(port_text)?,
            })
        }
        _ => {
            validate_host(trimmed)?;
            Ok(ServerSpec {
                host: trimmed.to_string(),
                port: DEFAULT_NTP_PORT,
            })
        }
    }
}

/// A successful SNTP exchange.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NtpSample {
    /// Measured offset and round-trip delay.
    pub adjustment: ClockAdjustment,
    /// Local time at which the reply was received.
    pub measured_at: SystemTime,
}

impl NtpSample {
    pub fn offset_ms(&self) -> f64 {
        self.adjustment.offset_ms
    }

    pub fn rtt_ms(&self) -> f64 {
        self.adjustment.rtt_ms
    }
}

/// Errors from a single SNTP query.
#[derive(Debug, thiserror::Error)]
pub enum NtpError {
    #[error("could not resolve '{host}': {reason}")]
    Resolve { host: String, reason: String },
    #[error("network error: {0}")]
    Io(#[from] std::io::Error),
    #[error("timed out waiting for a reply from {0}")]
    Timeout(String),
    #[error("invalid server response: {0}")]
    Packet(#[from] PacketError),
    #[error("server clock offset {offset_ms:.0} ms exceeds the plausibility limit")]
    ImplausibleOffset { offset_ms: f64 },
    #[error("server reply origin does not match our request (possible spoofing)")]
    OriginMismatch,
}

/// Query `spec` over UDP and measure the local clock offset.
///
/// Blocking; intended to run on the dedicated NTP worker thread.
pub fn query(spec: &ServerSpec, timeout: Duration) -> Result<NtpSample, NtpError> {
    let mut addrs = (spec.host.as_str(), spec.port)
        .to_socket_addrs()
        .map_err(|err| NtpError::Resolve {
            host: spec.host.clone(),
            reason: err.to_string(),
        })?;
    let addr = addrs.next().ok_or_else(|| NtpError::Resolve {
        host: spec.host.clone(),
        reason: "no addresses found".to_string(),
    })?;
    let bind_addr = if addr.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let socket = UdpSocket::bind(bind_addr)?;
    socket.connect(addr)?;
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))?;

    let t1 = SystemTime::now();
    socket.send(&packet::build_request(t1))?;
    let mut buf = [0_u8; 512];
    let len = socket.recv(&mut buf).map_err(|err| match err.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
            NtpError::Timeout(spec.display())
        }
        _ => NtpError::Io(err),
    })?;
    let t4 = SystemTime::now();

    let response = packet::parse_response(&buf[..len])?;

    // Anti-spoofing: the server must echo the exact transmit timestamp we sent.
    let origin_delta = match response.origin.duration_since(t1) {
        Ok(delta) => delta,
        Err(err) => err.duration(),
    };
    if origin_delta > Duration::from_millis(1) {
        return Err(NtpError::OriginMismatch);
    }

    let adjustment = packet::compute_adjustment(t1, response.receive, response.transmit, t4);
    if !adjustment.offset_ms.is_finite() || adjustment.offset_ms.abs() > MAX_PLAUSIBLE_OFFSET_MS {
        return Err(NtpError::ImplausibleOffset {
            offset_ms: adjustment.offset_ms,
        });
    }
    Ok(NtpSample {
        adjustment,
        measured_at: t4,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use std::time::Instant;

    fn mock_server(responder: impl Fn(&[u8]) -> Option<Vec<u8>> + Send + 'static) -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind mock server");
        let addr = socket.local_addr().expect("mock addr");
        std::thread::spawn(move || {
            let mut buf = [0_u8; 512];
            if let Ok((len, peer)) = socket.recv_from(&mut buf) {
                if let Some(response) = responder(&buf[..len]) {
                    let _ = socket.send_to(&response, peer);
                }
            }
        });
        addr
    }

    fn craft_response(request: &[u8], server_time: SystemTime, echo_origin: bool) -> Vec<u8> {
        let mut response = vec![0_u8; 48];
        // LI 0, VN 4, mode 4 (server).
        response[0] = 0x24;
        response[1] = 2; // stratum
        if echo_origin {
            response[24..32].copy_from_slice(&request[40..48]);
        }
        let (secs, frac) = packet::system_time_to_ntp_timestamp(server_time);
        response[32..36].copy_from_slice(&secs.to_be_bytes());
        response[36..40].copy_from_slice(&frac.to_be_bytes());
        response[40..44].copy_from_slice(&secs.to_be_bytes());
        response[44..48].copy_from_slice(&frac.to_be_bytes());
        response
    }

    fn spec_for(addr: SocketAddr) -> ServerSpec {
        ServerSpec::new("127.0.0.1", addr.port())
    }

    #[test]
    fn parses_valid_server_specs() {
        let spec = parse_server_spec("time.cloudflare.com").expect("valid");
        assert_eq!(spec.host, "time.cloudflare.com");
        assert_eq!(spec.port, 123);
        assert_eq!(spec.display(), "time.cloudflare.com");

        let spec = parse_server_spec("example.com:1123").expect("valid");
        assert_eq!(spec.port, 1123);
        assert_eq!(spec.display(), "example.com:1123");

        let spec = parse_server_spec(" 127.0.0.1 ").expect("valid");
        assert_eq!(spec.host, "127.0.0.1");
        assert_eq!(spec.port, 123);

        let spec = parse_server_spec("[::1]:1230").expect("valid");
        assert_eq!(spec.host, "::1");
        assert_eq!(spec.port, 1230);

        let spec = parse_server_spec("[::1]").expect("valid");
        assert_eq!(spec.host, "::1");
        assert_eq!(spec.port, 123);

        let spec = parse_server_spec("::1").expect("valid ipv6");
        assert_eq!(spec.host, "::1");
    }

    #[test]
    fn rejects_invalid_server_specs() {
        assert_eq!(parse_server_spec(""), Err(ServerSpecError::Empty));
        assert_eq!(parse_server_spec("   "), Err(ServerSpecError::Empty));
        assert_eq!(
            parse_server_spec("host:0"),
            Err(ServerSpecError::InvalidPort)
        );
        assert_eq!(
            parse_server_spec("host:99999"),
            Err(ServerSpecError::InvalidPort)
        );
        assert!(matches!(
            parse_server_spec("host:abc"),
            Err(ServerSpecError::InvalidHost(_))
        ));
        assert!(matches!(
            parse_server_spec("ho st"),
            Err(ServerSpecError::InvalidHost(_))
        ));
        assert!(matches!(
            parse_server_spec("http://x"),
            Err(ServerSpecError::InvalidHost(_))
        ));
        assert!(matches!(
            parse_server_spec("[nope]:123"),
            Err(ServerSpecError::InvalidHost(_))
        ));
        assert!(matches!(
            parse_server_spec("[::1]x"),
            Err(ServerSpecError::InvalidHost(_))
        ));
    }

    #[test]
    fn query_success_against_mock_server() {
        let addr = mock_server(|request| Some(craft_response(request, SystemTime::now(), true)));
        let sample = query(&spec_for(addr), Duration::from_secs(2)).expect("query must succeed");
        // Localhost exchange: offset should be tiny and RTT small but non-negative.
        assert!(
            sample.offset_ms().abs() < 500.0,
            "offset {}",
            sample.offset_ms()
        );
        assert!(sample.rtt_ms() >= 0.0);
        assert!(sample.rtt_ms() < 1000.0, "rtt {}", sample.rtt_ms());
    }

    #[test]
    fn query_times_out_without_reply() {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind silent server");
        let addr = socket.local_addr().expect("addr");
        let started = Instant::now();
        let err = query(&spec_for(addr), Duration::from_millis(150)).expect_err("must time out");
        assert!(matches!(err, NtpError::Timeout(_)), "got {err:?}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn query_rejects_origin_mismatch() {
        let addr = mock_server(|request| Some(craft_response(request, SystemTime::now(), false)));
        let err = query(&spec_for(addr), Duration::from_secs(2)).expect_err("must reject");
        assert!(matches!(err, NtpError::OriginMismatch), "got {err:?}");
    }

    #[test]
    fn query_rejects_garbage_response() {
        let addr = mock_server(|_request| Some(vec![0_u8; 48]));
        let err = query(&spec_for(addr), Duration::from_secs(2)).expect_err("must reject");
        assert!(matches!(err, NtpError::Packet(_)), "got {err:?}");
    }

    #[test]
    fn query_surfaces_kiss_of_death() {
        let addr = mock_server(|request| {
            let mut response = craft_response(request, SystemTime::now(), true);
            response[1] = 0;
            response[12..16].copy_from_slice(b"RATE");
            Some(response)
        });
        let err = query(&spec_for(addr), Duration::from_secs(2)).expect_err("must reject");
        match err {
            NtpError::Packet(PacketError::KissOfDeath(code)) => assert_eq!(code, "RATE"),
            other => panic!("expected kiss-o'-death, got {other:?}"),
        }
    }

    #[test]
    fn query_rejects_implausible_offset() {
        let server_time = SystemTime::now() + Duration::from_secs(2 * 86_400);
        let addr = mock_server(move |request| Some(craft_response(request, server_time, true)));
        let err = query(&spec_for(addr), Duration::from_secs(2)).expect_err("must reject");
        assert!(
            matches!(err, NtpError::ImplausibleOffset { .. }),
            "got {err:?}"
        );
    }

    #[test]
    fn offset_just_under_one_day_is_accepted() {
        let server_time = SystemTime::now() + Duration::from_secs(23 * 3600);
        let addr = mock_server(move |request| Some(craft_response(request, server_time, true)));
        let sample = query(&spec_for(addr), Duration::from_secs(2)).expect("under the limit");
        assert!(sample.offset_ms() > 0.0, "offset {}", sample.offset_ms());
    }

    #[test]
    fn query_accepts_version_3_server() {
        let addr = mock_server(|request| {
            let mut response = craft_response(request, SystemTime::now(), true);
            response[0] = (3 << 3) | 4;
            Some(response)
        });
        let sample = query(&spec_for(addr), Duration::from_secs(2)).expect("v3 is accepted");
        assert!(
            sample.offset_ms().abs() < 500.0,
            "offset {}",
            sample.offset_ms()
        );
    }

    #[test]
    fn query_reports_resolution_errors() {
        // A syntactically valid but nonexistent name must fail, not panic.
        let spec = ServerSpec::new("nonexistent.invalid.example.test", 123);
        let result = query(&spec, Duration::from_millis(500));
        assert!(result.is_err());
    }
}
