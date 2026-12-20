//! Wall-clock correction state and sleep / clock-jump detection.
//!
//! The NTP offset is stored as a monotonic-anchored correction that is added to the
//! system wall clock. Countdown timers and the stopwatch never use the wall clock
//! (they use `Instant`), so a wrong or stale offset can never make them drift.

use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local};

/// State of the NTP-backed clock correction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NtpState {
    /// Synchronization disabled; the local system clock is used verbatim.
    #[default]
    Off,
    /// A query is in flight (the previous offset is still applied).
    Syncing,
    /// Offset measured recently and considered valid.
    Synced,
    /// We had a valid offset but it can no longer be trusted (sleep/wake, long gap).
    Stale,
    /// Last query failed and no previous offset is available.
    Error,
}

impl NtpState {
    /// Short badge text for the header and status bar.
    pub fn badge(self) -> &'static str {
        match self {
            NtpState::Off => "OFF",
            NtpState::Syncing => "SYNCING",
            NtpState::Synced => "SYNCED",
            NtpState::Stale => "STALE",
            NtpState::Error => "ERROR",
        }
    }

    /// True when a measured offset is currently applied.
    pub fn has_offset(self) -> bool {
        matches!(self, NtpState::Synced | NtpState::Stale)
    }
}

/// THE authoritative corrected local clock for every display surface.
///
/// Header clock, Settings preview, World Clock, Timer end times and the quick
/// command preview must all derive their wall time from this helper so the
/// active NTP offset is applied exactly once and consistently.
pub fn corrected_now(wall: SystemTime, offset_ms: i64) -> DateTime<Local> {
    DateTime::<Local>::from(shift_system_time(wall, offset_ms))
}

/// Corrected UTC clock, for previews that need a timezone-independent instant.
pub fn corrected_utc_now(wall: SystemTime, offset_ms: i64) -> DateTime<chrono::Utc> {
    DateTime::<chrono::Utc>::from(shift_system_time(wall, offset_ms))
}

/// Shift a `SystemTime` by a signed millisecond offset, falling back to the
/// original time if the result would be out of range.
pub fn shift_system_time(time: SystemTime, offset_ms: i64) -> SystemTime {
    if offset_ms >= 0 {
        time + Duration::from_millis(offset_ms.unsigned_abs())
    } else {
        time.checked_sub(Duration::from_millis(offset_ms.unsigned_abs()))
            .unwrap_or(time)
    }
}

/// The NTP-corrected clock.
#[derive(Debug, Clone, Default)]
pub struct ClockSource {
    offset_ms: i64,
    rtt_ms: u64,
    server: Option<String>,
    last_sync_wall: Option<SystemTime>,
    last_sync_instant: Option<Instant>,
    state: NtpState,
    last_error: Option<String>,
}

impl ClockSource {
    pub fn state(&self) -> NtpState {
        self.state
    }

    pub fn offset_ms(&self) -> i64 {
        self.offset_ms
    }

    pub fn rtt_ms(&self) -> u64 {
        self.rtt_ms
    }

    pub fn server(&self) -> Option<&str> {
        self.server.as_deref()
    }

    pub fn last_sync_wall(&self) -> Option<SystemTime> {
        self.last_sync_wall
    }

    pub fn last_sync_instant(&self) -> Option<Instant> {
        self.last_sync_instant
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Corrected wall clock.
    pub fn corrected_now(&self) -> SystemTime {
        shift_system_time(SystemTime::now(), self.offset_ms)
    }

    /// Corrected local time.
    pub fn corrected_local(&self) -> DateTime<Local> {
        DateTime::<Local>::from(self.corrected_now())
    }

    /// Mark that a query is being sent. Keeps the previous offset applied.
    pub fn begin_sync(&mut self) {
        if self.state != NtpState::Synced {
            self.state = NtpState::Syncing;
        }
    }

    /// Apply a measured adjustment.
    pub fn apply(
        &mut self,
        offset_ms: f64,
        rtt_ms: f64,
        server: impl Into<String>,
        now_instant: Instant,
        now_wall: SystemTime,
    ) {
        self.offset_ms = offset_ms.round() as i64;
        self.rtt_ms = rtt_ms.max(0.0).round() as u64;
        self.server = Some(server.into());
        self.last_sync_wall = Some(now_wall);
        self.last_sync_instant = Some(now_instant);
        self.state = NtpState::Synced;
        self.last_error = None;
    }

    /// Record a failed query.
    pub fn fail(&mut self, message: impl Into<String>) {
        self.last_error = Some(message.into());
        self.state = if self.last_sync_wall.is_some() {
            NtpState::Stale
        } else {
            NtpState::Error
        };
    }

    /// The offset is no longer trustworthy (e.g. after sleep or a clock jump).
    pub fn mark_stale(&mut self) {
        if self.state == NtpState::Synced || self.state == NtpState::Syncing {
            self.state = NtpState::Stale;
        }
    }

    /// Turn synchronization off and stop applying any offset.
    pub fn set_off(&mut self) {
        self.state = NtpState::Off;
        self.offset_ms = 0;
        self.rtt_ms = 0;
    }
}

/// Direction of a detected clock discontinuity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpDirection {
    Forward,
    Backward,
}

/// A detected wall-clock discontinuity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JumpInfo {
    /// Wall clock delta in milliseconds.
    pub wall_delta_ms: i128,
    /// Monotonic delta in milliseconds.
    pub instant_delta_ms: i128,
}

impl JumpInfo {
    /// Wall delta minus monotonic delta.
    pub fn discrepancy_ms(&self) -> i128 {
        self.wall_delta_ms - self.instant_delta_ms
    }

    pub fn direction(&self) -> JumpDirection {
        if self.discrepancy_ms() >= 0 {
            JumpDirection::Forward
        } else {
            JumpDirection::Backward
        }
    }
}

/// Detects OS sleep/wake and external wall-clock jumps by comparing wall and
/// monotonic deltas between checks.
///
/// Assumes the monotonic clock does not advance across suspend; on platforms
/// where it does, a sleep is indistinguishable from ordinary elapsed time.
#[derive(Debug, Clone)]
pub struct JumpDetector {
    last_instant: Instant,
    last_wall: SystemTime,
}

impl JumpDetector {
    pub fn new(instant: Instant, wall: SystemTime) -> Self {
        Self {
            last_instant: instant,
            last_wall: wall,
        }
    }

    /// Check for a discontinuity. Returns `Some` when the wall/monotonic
    /// discrepancy exceeds `threshold`, and updates the anchors either way.
    pub fn check(
        &mut self,
        instant: Instant,
        wall: SystemTime,
        threshold: Duration,
    ) -> Option<JumpInfo> {
        let instant_delta_ms = instant
            .saturating_duration_since(self.last_instant)
            .as_millis();
        let wall_delta_ms = match wall.duration_since(self.last_wall) {
            Ok(delta) => delta.as_millis() as i128,
            Err(err) => -(err.duration().as_millis() as i128),
        };
        self.last_instant = instant;
        self.last_wall = wall;
        let info = JumpInfo {
            wall_delta_ms,
            instant_delta_ms: instant_delta_ms as i128,
        };
        if info.discrepancy_ms().abs() > i128::from(threshold.as_millis() as u64) {
            Some(info)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_time_positive_and_negative() {
        let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        assert_eq!(
            shift_system_time(base, 250),
            SystemTime::UNIX_EPOCH + Duration::from_millis(1_000_250)
        );
        assert_eq!(
            shift_system_time(base, -250),
            SystemTime::UNIX_EPOCH + Duration::from_millis(999_750)
        );
        let tiny = SystemTime::UNIX_EPOCH + Duration::from_millis(10);
        assert_eq!(
            shift_system_time(tiny, -100),
            SystemTime::UNIX_EPOCH - Duration::from_millis(90)
        );
        // Must not panic when the shift exceeds the platform clock range; the
        // exact saturation point differs between Windows (FILETIME) and Unix.
        let _ = shift_system_time(tiny, i64::MIN);
    }

    #[test]
    fn corrected_reads_share_one_offset_source() {
        let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let unshifted = DateTime::<Local>::from(wall).timestamp_millis();
        for offset in [0_i64, 157, -250] {
            let local = corrected_now(wall, offset);
            let utc = corrected_utc_now(wall, offset);
            // Both helpers represent the same instant...
            assert_eq!(local.timestamp_millis(), utc.timestamp_millis());
            // ...and apply exactly the requested offset.
            assert_eq!(local.timestamp_millis() - unshifted, offset);
        }
    }

    #[test]
    fn clock_source_applies_and_clears_offset() {
        let mut clock = ClockSource::default();
        assert_eq!(clock.state(), NtpState::Off);
        clock.begin_sync();
        assert_eq!(clock.state(), NtpState::Syncing);
        clock.apply(
            12.6,
            21.4,
            "time.cloudflare.com",
            Instant::now(),
            SystemTime::now(),
        );
        assert_eq!(clock.state(), NtpState::Synced);
        assert_eq!(clock.offset_ms(), 13);
        assert_eq!(clock.rtt_ms(), 21);
        clock.mark_stale();
        assert_eq!(clock.state(), NtpState::Stale);
        assert!(clock.state().has_offset());
        clock.set_off();
        assert_eq!(clock.state(), NtpState::Off);
        assert_eq!(clock.offset_ms(), 0);
    }

    #[test]
    fn clock_source_failure_states() {
        let mut clock = ClockSource::default();
        clock.fail("unreachable");
        assert_eq!(clock.state(), NtpState::Error);
        clock.apply(1.0, 2.0, "srv", Instant::now(), SystemTime::now());
        clock.fail("timeout");
        assert_eq!(clock.state(), NtpState::Stale);
        assert_eq!(clock.last_error(), Some("timeout"));
    }

    #[test]
    fn jump_detector_ignores_small_skew() {
        let base_i = Instant::now();
        let base_w = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let mut det = JumpDetector::new(base_i, base_w);
        let info = det.check(
            base_i + Duration::from_secs(10),
            base_w + Duration::from_secs(10),
            Duration::from_secs(2),
        );
        assert!(info.is_none());
    }

    #[test]
    fn jump_detector_detects_sleep() {
        let base_i = Instant::now();
        let base_w = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let mut det = JumpDetector::new(base_i, base_w);
        // Monotonic advanced 1s (may freeze during sleep) while wall advanced 1h.
        let info = det.check(
            base_i + Duration::from_secs(1),
            base_w + Duration::from_secs(3600),
            Duration::from_secs(2),
        );
        let info = info.expect("sleep must be detected");
        assert_eq!(info.direction(), JumpDirection::Forward);
        assert_eq!(info.discrepancy_ms(), 3_599_000);
    }

    #[test]
    fn jump_detector_detects_backward_clock_change() {
        let base_i = Instant::now();
        let base_w = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let mut det = JumpDetector::new(base_i, base_w);
        let info = det.check(
            base_i + Duration::from_secs(1),
            base_w - Duration::from_secs(5),
            Duration::from_secs(2),
        );
        let info = info.expect("clock change must be detected");
        assert_eq!(info.direction(), JumpDirection::Backward);
    }

    #[test]
    fn jump_detector_updates_anchor_after_jump() {
        let base_i = Instant::now();
        let base_w = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let mut det = JumpDetector::new(base_i, base_w);
        let i1 = base_i + Duration::from_secs(1);
        let w1 = base_w + Duration::from_secs(3600);
        assert!(det.check(i1, w1, Duration::from_secs(2)).is_some());
        // Immediately afterwards, no further jump should be reported.
        assert!(det
            .check(
                i1 + Duration::from_secs(1),
                w1 + Duration::from_secs(1),
                Duration::from_secs(2)
            )
            .is_none());
    }

    #[test]
    fn jump_threshold_is_exclusive() {
        let base_i = Instant::now();
        let base_w = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let mut det = JumpDetector::new(base_i, base_w);
        // A discrepancy exactly equal to the threshold is not a jump.
        assert!(det
            .check(
                base_i + Duration::from_secs(3),
                base_w + Duration::from_secs(5),
                Duration::from_secs(2)
            )
            .is_none());
        // One second beyond it is.
        assert!(det
            .check(
                base_i + Duration::from_secs(4),
                base_w + Duration::from_secs(9),
                Duration::from_secs(2)
            )
            .is_some());
    }
}
