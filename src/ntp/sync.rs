//! NTP polling policy: startup sync, adaptive intervals, backoff and wake resync.

use std::time::{Duration, Instant};

use crate::config::{NtpConfig, NtpMode};

/// Delay after startup before the first sync.
pub const STARTUP_DELAY: Duration = Duration::from_secs(2);
/// Minimum interval between queries.
pub const MIN_INTERVAL: Duration = Duration::from_secs(30);
/// Longest backoff after repeated failures.
pub const MAX_BACKOFF: Duration = Duration::from_secs(60 * 60);

/// Decides when the next NTP query should run.
#[derive(Debug, Clone)]
pub struct NtpSchedule {
    config: NtpConfig,
    next_due: Option<Instant>,
    current_interval: Duration,
    consecutive_failures: u32,
}

impl NtpSchedule {
    pub fn new(config: NtpConfig, now: Instant) -> Self {
        let mut schedule = Self {
            config,
            next_due: None,
            current_interval: Duration::ZERO,
            consecutive_failures: 0,
        };
        schedule.reset(now);
        schedule
    }

    pub fn config(&self) -> &NtpConfig {
        &self.config
    }

    /// Replace the configuration and re-arm from now.
    pub fn configure(&mut self, config: NtpConfig, now: Instant) {
        self.config = config;
        self.consecutive_failures = 0;
        self.reset(now);
    }

    fn reset(&mut self, now: Instant) {
        self.current_interval = self.base_interval();
        self.next_due = match self.config.mode {
            NtpMode::Off => None,
            NtpMode::SemiAutomatic | NtpMode::Automatic => Some(now + STARTUP_DELAY),
        };
    }

    fn base_interval(&self) -> Duration {
        match self.config.mode {
            NtpMode::Off => Duration::ZERO,
            NtpMode::SemiAutomatic => {
                Duration::from_secs(self.config.semi_interval_minutes.max(1).saturating_mul(60))
                    .max(MIN_INTERVAL)
            }
            NtpMode::Automatic => {
                Duration::from_secs(self.config.auto_interval_minutes.max(1).saturating_mul(60))
                    .max(MIN_INTERVAL)
            }
        }
    }

    pub fn mode(&self) -> NtpMode {
        self.config.mode
    }

    pub fn is_due(&self, now: Instant) -> bool {
        self.next_due.is_some_and(|due| now >= due)
    }

    pub fn due_in(&self, now: Instant) -> Option<Duration> {
        self.next_due.map(|due| due.saturating_duration_since(now))
    }

    /// A query is in flight; hold the schedule until the result arrives.
    pub fn mark_in_flight(&mut self) {
        self.next_due = None;
    }

    /// Record the outcome of a query and schedule the next one.
    pub fn on_result(&mut self, now: Instant, success: bool) {
        if self.config.mode == NtpMode::Off {
            self.next_due = None;
            return;
        }
        if success {
            self.consecutive_failures = 0;
            self.current_interval = self.base_interval();
        } else {
            self.consecutive_failures = self.consecutive_failures.saturating_add(1);
            self.current_interval = self
                .current_interval
                .saturating_mul(2)
                .clamp(MIN_INTERVAL, MAX_BACKOFF);
        }
        self.next_due = Some(now + self.current_interval);
    }

    /// Sleep/wake or clock jump detected: query immediately in automatic mode.
    pub fn on_wake(&mut self, now: Instant) {
        if self.config.mode == NtpMode::Automatic {
            self.next_due = Some(now);
        }
    }

    /// Force an immediate query (manual "Sync Now"), regardless of mode.
    pub fn request_now(&mut self, now: Instant) {
        self.next_due = Some(now);
    }

    pub fn current_interval(&self) -> Duration {
        self.current_interval
    }

    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::NtpServerChoice;

    fn config(mode: NtpMode) -> NtpConfig {
        NtpConfig {
            mode,
            semi_interval_minutes: 30,
            auto_interval_minutes: 15,
            server: NtpServerChoice::Cloudflare,
            custom_server: String::new(),
        }
    }

    #[test]
    fn startup_sync_is_delayed_not_immediate() {
        let now = Instant::now();
        let schedule = NtpSchedule::new(config(NtpMode::Automatic), now);
        assert!(!schedule.is_due(now));
        assert!(schedule.is_due(now + STARTUP_DELAY));
    }

    #[test]
    fn off_mode_never_becomes_due() {
        let now = Instant::now();
        let schedule = NtpSchedule::new(config(NtpMode::Off), now);
        assert!(!schedule.is_due(now + Duration::from_secs(86_400)));
        assert!(schedule.due_in(now).is_none());
    }

    #[test]
    fn success_reschedules_at_base_interval() {
        let now = Instant::now();
        let mut schedule = NtpSchedule::new(config(NtpMode::SemiAutomatic), now);
        schedule.mark_in_flight();
        assert!(!schedule.is_due(now));
        schedule.on_result(now, true);
        assert_eq!(schedule.current_interval(), Duration::from_secs(1800));
        assert!(schedule.is_due(now + Duration::from_secs(1800)));
        assert!(!schedule.is_due(now + Duration::from_secs(1799)));
    }

    #[test]
    fn failures_back_off_exponentially_with_cap() {
        let now = Instant::now();
        let mut schedule = NtpSchedule::new(config(NtpMode::Automatic), now);
        schedule.on_result(now, false);
        let first = schedule.current_interval();
        schedule.on_result(now, false);
        let second = schedule.current_interval();
        assert!(second > first);
        for _ in 0..10 {
            schedule.on_result(now, false);
        }
        assert_eq!(schedule.current_interval(), MAX_BACKOFF);
        schedule.on_result(now, true);
        assert_eq!(schedule.current_interval(), Duration::from_secs(900));
        assert_eq!(schedule.consecutive_failures(), 0);
    }

    #[test]
    fn wake_triggers_immediate_sync_only_in_auto_mode() {
        let now = Instant::now();
        let mut auto = NtpSchedule::new(config(NtpMode::Automatic), now);
        auto.on_wake(now);
        assert!(auto.is_due(now));

        let mut semi = NtpSchedule::new(config(NtpMode::SemiAutomatic), now);
        semi.on_wake(now);
        assert!(!semi.is_due(now));
    }

    #[test]
    fn configure_resets_state() {
        let now = Instant::now();
        let mut schedule = NtpSchedule::new(config(NtpMode::Automatic), now);
        schedule.on_result(now, false);
        schedule.on_result(now, false);
        schedule.configure(config(NtpMode::Off), now);
        assert_eq!(schedule.consecutive_failures(), 0);
        assert!(!schedule.is_due(now + Duration::from_secs(100_000)));
    }

    #[test]
    fn request_now_forces_query_in_any_mode() {
        let now = Instant::now();
        let mut schedule = NtpSchedule::new(config(NtpMode::Off), now);
        schedule.request_now(now);
        assert!(schedule.is_due(now));
    }

    #[test]
    fn tiny_intervals_are_floored() {
        let now = Instant::now();
        let mut cfg = config(NtpMode::SemiAutomatic);
        cfg.semi_interval_minutes = 0;
        let mut schedule = NtpSchedule::new(cfg, now);
        schedule.on_result(now, true);
        assert!(schedule.current_interval() >= MIN_INTERVAL);
    }
}
