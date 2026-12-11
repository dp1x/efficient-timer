//! RFC 4330 SNTP packet encoding/decoding and clock offset math.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Length of an SNTP packet in bytes.
pub const NTP_PACKET_LEN: usize = 48;
/// Standard SNTP UDP port.
pub const NTP_PORT: u16 = 123;
/// Seconds between the NTP epoch (1900-01-01) and the Unix epoch (1970-01-01).
pub const NTP_UNIX_EPOCH_OFFSET_SECS: u64 = 2_208_988_800;

/// Errors detected while validating a server response.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PacketError {
    /// The response buffer is shorter than a complete SNTP packet.
    #[error("SNTP response too short: {len} bytes (expected at least 48)")]
    ResponseTooShort {
        /// Length of the buffer that was supplied.
        len: usize,
    },
    /// The response mode is not the server mode (4).
    #[error("unexpected SNTP mode {0} (expected 4, server)")]
    InvalidMode(u8),
    /// The response uses an SNTP version other than 3 or 4.
    #[error("unsupported SNTP version {0} (expected 3 or 4)")]
    UnsupportedVersion(u8),
    /// The server returned a kiss-o'-death response (stratum 0).
    #[error("server returned kiss-o'-death code {0}")]
    KissOfDeath(String),
    /// The server transmit timestamp is all zeroes.
    #[error("server transmit timestamp is zero")]
    ZeroTransmitTimestamp,
    /// The server reports that its clock is not synchronized (leap indicator 3).
    #[error("server is unsynchronized (leap indicator 3)")]
    Unsynchronized,
}

/// A decoded SNTP server response.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedResponse {
    /// Leap indicator: 0 normal, 1 last minute has 61 seconds, 2 last minute has 59
    /// seconds, 3 unsynchronized.
    pub leap_indicator: u8,
    /// SNTP protocol version.
    pub version: u8,
    /// Protocol mode; a server response is mode 4.
    pub mode: u8,
    /// Server stratum. Stratum 0 is a kiss-o'-death response.
    pub stratum: u8,
    /// Origin timestamp copied from the client request.
    pub origin: SystemTime,
    /// Time at which the server received the request.
    pub receive: SystemTime,
    /// Time at which the server sent the response.
    pub transmit: SystemTime,
}

/// Build a 48-byte client request (LI=0, VN=4, Mode=3) with the given transmit timestamp.
pub fn build_request(transmit: SystemTime) -> [u8; NTP_PACKET_LEN] {
    let mut buf = [0u8; NTP_PACKET_LEN];
    // LI=0, version 4, mode 3 (client).
    buf[0] = (4 << 3) | 3;

    let (seconds, fraction) = system_time_to_ntp_timestamp(transmit);
    buf[40..44].copy_from_slice(&seconds.to_be_bytes());
    buf[44..48].copy_from_slice(&fraction.to_be_bytes());
    buf
}

/// Decode and validate a server response buffer.
pub fn parse_response(buf: &[u8]) -> Result<ParsedResponse, PacketError> {
    let packet = buf
        .get(..NTP_PACKET_LEN)
        .ok_or(PacketError::ResponseTooShort { len: buf.len() })?;

    let first = packet[0];
    let leap_indicator = first >> 6;
    let version = (first >> 3) & 0x07;
    let mode = first & 0x07;

    if mode != 4 {
        return Err(PacketError::InvalidMode(mode));
    }
    if !matches!(version, 3 | 4) {
        return Err(PacketError::UnsupportedVersion(version));
    }
    if leap_indicator == 3 {
        return Err(PacketError::Unsynchronized);
    }

    let stratum = packet[1];
    if stratum == 0 {
        return Err(PacketError::KissOfDeath(read_kiss_code(packet)));
    }

    let transmit_seconds = read_u32(packet, 40);
    let transmit_fraction = read_u32(packet, 44);
    if transmit_seconds == 0 && transmit_fraction == 0 {
        return Err(PacketError::ZeroTransmitTimestamp);
    }

    Ok(ParsedResponse {
        leap_indicator,
        version,
        mode,
        stratum,
        origin: read_timestamp(packet, 24),
        receive: read_timestamp(packet, 32),
        transmit: ntp_timestamp_to_system_time(transmit_seconds, transmit_fraction),
    })
}

/// Convert an NTP 64-bit timestamp (seconds since 1900, fraction) to SystemTime.
pub fn ntp_timestamp_to_system_time(seconds: u32, fraction: u32) -> SystemTime {
    let now = system_time_to_unix_nanos(SystemTime::now()) / 1_000_000_000;
    ntp_timestamp_to_system_time_at(seconds, fraction, now)
}

/// [`ntp_timestamp_to_system_time`] with the era resolved against an explicit
/// Unix time, so golden vectors are deterministic.
pub fn ntp_timestamp_to_system_time_at(
    seconds: u32,
    fraction: u32,
    now_unix_secs: i128,
) -> SystemTime {
    let nanos = ((fraction as u64) * 1_000_000_000) >> 32;
    let unix_seconds = ntp_seconds_to_unix_at(seconds, now_unix_secs);
    let total_nanos = unix_seconds
        .saturating_mul(1_000_000_000)
        .saturating_add(nanos as i128);
    let magnitude_nanos = u64::try_from(total_nanos.unsigned_abs()).unwrap_or(u64::MAX);
    let magnitude = Duration::from_nanos(magnitude_nanos);

    if total_nanos >= 0 {
        UNIX_EPOCH.checked_add(magnitude).unwrap_or(UNIX_EPOCH)
    } else {
        UNIX_EPOCH.checked_sub(magnitude).unwrap_or(UNIX_EPOCH)
    }
}

/// Convert SystemTime to an NTP 64-bit timestamp (seconds, fraction).
pub fn system_time_to_ntp_timestamp(time: SystemTime) -> (u32, u32) {
    let Ok(duration) = time.duration_since(UNIX_EPOCH) else {
        return (0, 0);
    };

    let seconds = (duration.as_secs() as u32).wrapping_add(NTP_UNIX_EPOCH_OFFSET_SECS as u32);
    let nanos = duration.subsec_nanos();
    let fraction = (((nanos as u128) << 32) / 1_000_000_000) as u32;
    (seconds, fraction)
}

/// Measured clock adjustment from a full 4-timestamp exchange.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockAdjustment {
    /// Estimated offset of the server clock relative to local: ((t2-t1)+(t3-t4))/2,
    /// in milliseconds. Positive means the local clock is behind.
    pub offset_ms: f64,
    /// Round-trip delay: (t4-t1)-(t3-t2), in milliseconds.
    pub rtt_ms: f64,
}

/// Compute offset and RTT from the four timestamps.
pub fn compute_adjustment(
    t1: SystemTime,
    t2: SystemTime,
    t3: SystemTime,
    t4: SystemTime,
) -> ClockAdjustment {
    let t1_ns = system_time_to_unix_nanos(t1);
    let t2_ns = system_time_to_unix_nanos(t2);
    let t3_ns = system_time_to_unix_nanos(t3);
    let t4_ns = system_time_to_unix_nanos(t4);

    // Signed i128 arithmetic: (t3 - t4) is legitimately negative when the server
    // clock is behind, so saturating subtraction would corrupt the offset.
    let offset_ns = ((t2_ns - t1_ns) + (t3_ns - t4_ns)) / 2;
    let rtt_ns = (t4_ns - t1_ns) - (t3_ns - t2_ns);

    ClockAdjustment {
        offset_ms: offset_ns as f64 / 1_000_000.0,
        rtt_ms: (rtt_ns as f64 / 1_000_000.0).max(0.0),
    }
}

/// Read a big-endian u32 at `offset`, returning zero if the range is unavailable.
fn read_u32(buf: &[u8], offset: usize) -> u32 {
    let bytes = buf
        .get(offset..offset.saturating_add(4))
        .and_then(|slice| <[u8; 4]>::try_from(slice).ok())
        .unwrap_or([0u8; 4]);
    u32::from_be_bytes(bytes)
}

/// Read a 64-bit NTP timestamp at `offset` and convert it to SystemTime.
fn read_timestamp(buf: &[u8], offset: usize) -> SystemTime {
    ntp_timestamp_to_system_time(
        read_u32(buf, offset),
        read_u32(buf, offset.saturating_add(4)),
    )
}

/// Extract the four-byte kiss-o'-death code as a lossy ASCII string.
fn read_kiss_code(buf: &[u8]) -> String {
    match buf.get(12..16) {
        Some(code) => String::from_utf8_lossy(code).into_owned(),
        None => String::new(),
    }
}

/// Resolve 32-bit NTP seconds into Unix seconds relative to `now_unix_secs`.
///
/// The NTP seconds field repeats every 136 years. This chooses the era-0 or
/// era-1 interpretation closest to the reference time, which keeps
/// contemporary timestamps correct across the 2036 rollover. A timestamp far
/// from the reference era is inherently ambiguous without external era context.
pub fn ntp_seconds_to_unix_at(seconds: u32, now_unix_secs: i128) -> i128 {
    let era0 = seconds as i128 - NTP_UNIX_EPOCH_OFFSET_SECS as i128;
    let era1 = era0 + (1i128 << 32);

    if (era1 - now_unix_secs).unsigned_abs() < (era0 - now_unix_secs).unsigned_abs() {
        era1
    } else {
        era0
    }
}

/// Represent SystemTime as a signed nanosecond count relative to the Unix epoch.
fn system_time_to_unix_nanos(time: SystemTime) -> i128 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(value)
    }

    fn millis(value: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(value)
    }

    fn assert_round_trip(time: SystemTime) {
        let (seconds, fraction) = system_time_to_ntp_timestamp(time);
        let decoded = ntp_timestamp_to_system_time(seconds, fraction);
        let difference = match decoded.duration_since(time) {
            Ok(duration) => duration,
            Err(error) => error.duration(),
        };
        assert!(
            difference < Duration::from_micros(1),
            "round trip differed by {difference:?} for {time:?}"
        );
    }

    fn server_response(
        origin: SystemTime,
        receive: SystemTime,
        transmit: SystemTime,
    ) -> [u8; NTP_PACKET_LEN] {
        let mut buf = [0u8; NTP_PACKET_LEN];
        // LI=0, version 4, mode 4 (server).
        buf[0] = (4 << 3) | 4;
        buf[1] = 2;
        buf[12..16].copy_from_slice(b"LOCL");

        for (offset, time) in [(24, origin), (32, receive), (40, transmit)] {
            let (seconds, fraction) = system_time_to_ntp_timestamp(time);
            buf[offset..offset + 4].copy_from_slice(&seconds.to_be_bytes());
            buf[offset + 4..offset + 8].copy_from_slice(&fraction.to_be_bytes());
        }
        buf
    }

    #[test]
    fn timestamp_round_trip() {
        assert_round_trip(UNIX_EPOCH);
        assert_round_trip(
            UNIX_EPOCH + Duration::from_secs(1_700_000_000) + Duration::from_nanos(123_456_789),
        );
        assert_round_trip(UNIX_EPOCH + Duration::from_secs(1_767_225_600));
    }

    #[test]
    fn known_2026_timestamp() {
        // 2026-01-01T00:00:00Z is 1_767_225_600 Unix seconds.
        let time = UNIX_EPOCH + Duration::from_secs(1_767_225_600);
        assert_eq!(system_time_to_ntp_timestamp(time), (3_976_214_400, 0));
    }

    /// 2026-01-01T00:00:00Z as Unix seconds.
    const NOW_2026: i128 = 1_767_225_600;

    /// Bit-exact server reply for the 2026 epoch: origin 0xED003780.0,
    /// receive 0xED003781.8, transmit 0xED003782.4.
    fn golden_response() -> [u8; NTP_PACKET_LEN] {
        let mut buf = [0u8; NTP_PACKET_LEN];
        buf[0] = 0x24; // LI 0, VN 4, mode 4 (server)
        buf[1] = 2; // stratum
        buf[2] = 0x06; // poll
        buf[3] = 0xEC; // precision
        buf[12..16].copy_from_slice(b"LOCL");
        buf[16..24].copy_from_slice(&[0xED, 0x00, 0x37, 0x00, 0, 0, 0, 0]);
        buf[24..32].copy_from_slice(&[0xED, 0x00, 0x37, 0x80, 0, 0, 0, 0]);
        buf[32..40].copy_from_slice(&[0xED, 0x00, 0x37, 0x81, 0x80, 0, 0, 0]);
        buf[40..48].copy_from_slice(&[0xED, 0x00, 0x37, 0x82, 0x40, 0, 0, 0]);
        buf
    }

    #[test]
    fn request_is_bit_exact_for_2026_epoch() {
        let request = build_request(UNIX_EPOCH + Duration::from_secs(1_767_225_600));
        let mut expected = [0u8; NTP_PACKET_LEN];
        expected[0] = 0x23;
        expected[40..44].copy_from_slice(&[0xED, 0x00, 0x37, 0x80]);
        assert_eq!(request, expected);
    }

    #[test]
    fn parse_bit_exact_server_response() {
        let parsed = parse_response(&golden_response()).expect("valid golden response");
        assert_eq!(parsed.leap_indicator, 0);
        assert_eq!(parsed.version, 4);
        assert_eq!(parsed.mode, 4);
        assert_eq!(parsed.stratum, 2);
        assert_eq!(
            parsed.origin,
            ntp_timestamp_to_system_time_at(0xED00_3780, 0, NOW_2026)
        );
        assert_eq!(
            parsed.receive,
            ntp_timestamp_to_system_time_at(0xED00_3781, 0x8000_0000, NOW_2026)
        );
        assert_eq!(
            parsed.transmit,
            ntp_timestamp_to_system_time_at(0xED00_3782, 0x4000_0000, NOW_2026)
        );
    }

    #[test]
    fn era_resolution_uses_reference_time() {
        assert_eq!(ntp_seconds_to_unix_at(0xED00_3780, NOW_2026), NOW_2026);
        let next_era = NOW_2026 + (1i128 << 32);
        assert_eq!(ntp_seconds_to_unix_at(0xED00_3780, next_era), next_era);
    }

    #[test]
    fn fraction_half_second_is_not_time_dependent() {
        let half = ntp_timestamp_to_system_time_at(100, 0x8000_0000, 1_700_000_000);
        assert_eq!(
            half.duration_since(UNIX_EPOCH)
                .expect("post epoch")
                .subsec_nanos(),
            500_000_000
        );
        let quarter = ntp_timestamp_to_system_time_at(100, 0x4000_0000, 1_700_000_000);
        assert_eq!(
            quarter
                .duration_since(UNIX_EPOCH)
                .expect("post epoch")
                .subsec_nanos(),
            250_000_000
        );
    }

    #[test]
    fn accepts_version_3() {
        let mut buf = golden_response();
        buf[0] = (3 << 3) | 4;
        let parsed = parse_response(&buf).expect("version 3 is valid");
        assert_eq!(parsed.version, 3);
    }

    #[test]
    fn accepts_leap_indicator_1_and_2() {
        for leap in [1u8, 2] {
            let mut buf = golden_response();
            buf[0] = (leap << 6) | (4 << 3) | 4;
            let parsed = parse_response(&buf).expect("LI 1/2 are valid");
            assert_eq!(parsed.leap_indicator, leap);
        }
    }

    #[test]
    fn rejects_kiss_code_non_ascii() {
        let mut buf = golden_response();
        buf[1] = 0;
        buf[12..16].copy_from_slice(&[0xFF, 0xFE, 0x00, 0x01]);
        match parse_response(&buf) {
            Err(PacketError::KissOfDeath(code)) => {
                assert!(code.contains('\u{FFFD}'), "lossy code was {code:?}");
            }
            other => panic!("expected kiss-o'-death, got {other:?}"),
        }
    }

    #[test]
    fn request_has_expected_header_and_transmit_timestamp() {
        let time = UNIX_EPOCH + Duration::from_secs(1_767_225_600) + Duration::from_millis(500);
        let request = build_request(time);

        assert_eq!(request.len(), NTP_PACKET_LEN);
        assert_eq!(request[0], 0x23);

        let seconds = u32::from_be_bytes([request[40], request[41], request[42], request[43]]);
        let fraction = u32::from_be_bytes([request[44], request[45], request[46], request[47]]);
        assert_eq!((seconds, fraction), system_time_to_ntp_timestamp(time));
        assert_eq!(
            ntp_timestamp_to_system_time(seconds, fraction),
            time,
            "the transmit timestamp must decode back to the original time"
        );
    }

    #[test]
    fn parses_valid_server_response() {
        let origin = seconds(1_767_225_600);
        let receive = seconds(1_767_225_601);
        let transmit = seconds(1_767_225_602);
        let buf = server_response(origin, receive, transmit);

        let parsed = match parse_response(&buf) {
            Ok(parsed) => parsed,
            Err(error) => panic!("valid response rejected: {error}"),
        };

        assert_eq!(parsed.mode, 4);
        assert_eq!(parsed.version, 4);
        assert_eq!(parsed.stratum, 2);
        assert_eq!(parsed.origin, origin);
        assert_eq!(parsed.receive, receive);
        assert_eq!(parsed.transmit, transmit);
    }

    #[test]
    fn rejects_short_buffer() {
        assert!(matches!(
            parse_response(&[0u8; NTP_PACKET_LEN - 1]),
            Err(PacketError::ResponseTooShort { len: 47 })
        ));
    }

    #[test]
    fn rejects_client_mode() {
        let mut buf = server_response(seconds(1), seconds(2), seconds(3));
        buf[0] = (4 << 3) | 3;
        assert!(matches!(
            parse_response(&buf),
            Err(PacketError::InvalidMode(3))
        ));
    }

    #[test]
    fn rejects_kiss_of_death() {
        let mut buf = server_response(seconds(1), seconds(2), seconds(3));
        buf[1] = 0;
        buf[12..16].copy_from_slice(b"RATE");

        match parse_response(&buf) {
            Err(PacketError::KissOfDeath(code)) => assert_eq!(code, "RATE"),
            other => panic!("expected kiss-o'-death, got {other:?}"),
        }
    }

    #[test]
    fn rejects_zero_transmit_timestamp() {
        let mut buf = server_response(seconds(1), seconds(2), seconds(3));
        buf[40..48].fill(0);
        assert!(matches!(
            parse_response(&buf),
            Err(PacketError::ZeroTransmitTimestamp)
        ));
    }

    #[test]
    fn rejects_unsynchronized_server() {
        let mut buf = server_response(seconds(1), seconds(2), seconds(3));
        buf[0] = (3 << 6) | (4 << 3) | 4;
        assert!(matches!(
            parse_response(&buf),
            Err(PacketError::Unsynchronized)
        ));
    }

    #[test]
    fn computes_symmetric_adjustment() {
        let adjustment = compute_adjustment(seconds(100), seconds(105), seconds(105), seconds(110));
        assert_eq!(adjustment.offset_ms, 0.0);
        assert_eq!(adjustment.rtt_ms, 10_000.0);
    }

    #[test]
    fn computes_asymmetric_adjustment() {
        let adjustment = compute_adjustment(seconds(0), seconds(2), seconds(3), seconds(10));
        assert_eq!(adjustment.offset_ms, -2_500.0);
        assert_eq!(adjustment.rtt_ms, 9_000.0);
    }

    #[test]
    fn computes_positive_offset() {
        let adjustment = compute_adjustment(seconds(0), millis(600), millis(600), millis(200));
        assert_eq!(adjustment.offset_ms, 500.0);
        assert_eq!(adjustment.rtt_ms, 200.0);
    }
}
