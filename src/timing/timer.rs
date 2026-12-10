//! Countdown timer state machine driven by a monotonic clock.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use crate::clock::shift_system_time;

pub type TimerId = u64;

/// Result of advancing a timer to the current instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerTick {
    /// Not running.
    Idle,
    /// Still counting down.
    Running,
    /// Reached zero and stopped (alert should fire).
    Fired,
    /// Reached zero and restarted from the top (loop mode).
    Looped,
}

/// A single named countdown.
///
/// Invariants (checked in tests via [`CountdownTimer::invariant`]):
/// - `total >= MIN_TOTAL`
/// - `remaining <= total`
/// - `running` implies an `anchor`, and the anchor exists only while running
/// - `finished` implies not running and zero remaining
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountdownTimer {
    pub id: TimerId,
    pub name: String,
    pub total: Duration,
    /// Remaining time captured at `anchor`.
    pub remaining: Duration,
    /// Instant at which `remaining` was captured, while running.
    pub anchor: Option<Instant>,
    pub running: bool,
    pub looping: bool,
    pub sound: Option<PathBuf>,
    pub finished: bool,
}

impl CountdownTimer {
    /// Smallest accepted total duration.
    pub const MIN_TOTAL: Duration = Duration::from_millis(1);

    pub fn new(id: TimerId, name: impl Into<String>, total: Duration) -> Self {
        Self {
            id,
            name: name.into(),
            total: total.max(Self::MIN_TOTAL),
            remaining: total.max(Self::MIN_TOTAL),
            anchor: None,
            running: false,
            looping: false,
            sound: None,
            finished: false,
        }
    }

    /// Remaining time at `now`, accounting for the running anchor.
    pub fn effective_remaining(&self, now: Instant) -> Duration {
        match self.anchor {
            Some(anchor) if self.running => {
                self.remaining.saturating_sub(now.saturating_duration_since(anchor))
            }
            _ => self.remaining,
        }
    }

    /// Fraction elapsed in `[0.0, 1.0]`.
    pub fn progress(&self, now: Instant) -> f32 {
        let total = self.total.as_secs_f32();
        if total <= 0.0 {
            return 1.0;
        }
        1.0 - (self.effective_remaining(now).as_secs_f32() / total).clamp(0.0, 1.0)
    }

    /// Start or resume.
    pub fn start(&mut self, now: Instant) {
        if self.running {
            return;
        }
        if self.remaining.is_zero() {
            self.remaining = self.total;
        }
        self.finished = false;
        self.anchor = Some(now);
        self.running = true;
    }

    /// Pause, folding elapsed time into `remaining`.
    pub fn pause(&mut self, now: Instant) {
        if !self.running {
            return;
        }
        self.remaining = self.effective_remaining(now);
        self.anchor = None;
        self.running = false;
    }

    /// Restore the full duration, stopped.
    pub fn reset(&mut self) {
        self.remaining = self.total;
        self.anchor = None;
        self.running = false;
        self.finished = false;
    }

    /// Advance the state machine to `now`.
    pub fn tick(&mut self, now: Instant) -> TimerTick {
        if !self.running {
            return TimerTick::Idle;
        }
        if !self.effective_remaining(now).is_zero() {
            return TimerTick::Running;
        }
        if self.looping {
            self.remaining = self.total;
            self.anchor = Some(now);
            TimerTick::Looped
        } else {
            self.remaining = Duration::ZERO;
            self.anchor = None;
            self.running = false;
            self.finished = true;
            TimerTick::Fired
        }
    }

    /// Wall-clock time at which a running timer will finish.
    pub fn projected_end(&self, now: Instant, now_wall: SystemTime) -> Option<SystemTime> {
        if !self.running {
            return None;
        }
        let remaining_ms = self.effective_remaining(now).as_millis() as i64;
        Some(shift_system_time(now_wall, remaining_ms))
    }

    /// Debug-only consistency check used by the invariant tests.
    pub fn invariant(&self) -> Result<(), &'static str> {
        if self.total < Self::MIN_TOTAL {
            return Err("total below minimum");
        }
        if self.remaining > self.total {
            return Err("remaining exceeds total");
        }
        if self.running && self.anchor.is_none() {
            return Err("running without anchor");
        }
        if !self.running && self.anchor.is_some() {
            return Err("anchor while not running");
        }
        if self.finished && (self.running || !self.remaining.is_zero()) {
            return Err("finished but running or remaining");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Instant {
        Instant::now()
    }

    fn check(timer: &CountdownTimer) {
        assert_eq!(timer.invariant(), Ok(()));
    }

    #[test]
    fn counts_down_and_fires_exactly_at_total() {
        let t0 = base();
        let mut timer = CountdownTimer::new(1, "tea", Duration::from_secs(60));
        check(&timer);
        timer.start(t0);
        check(&timer);
        assert_eq!(timer.tick(t0 + Duration::from_secs(30)), TimerTick::Running);
        check(&timer);
        assert_eq!(
            timer.effective_remaining(t0 + Duration::from_secs(30)),
            Duration::from_secs(30)
        );
        assert_eq!(timer.tick(t0 + Duration::from_secs(59)), TimerTick::Running);
        assert_eq!(timer.tick(t0 + Duration::from_secs(60)), TimerTick::Fired);
        check(&timer);
        assert!(timer.finished);
        assert_eq!(timer.remaining, Duration::ZERO);
    }

    #[test]
    fn pause_and_resume_accumulate_correctly() {
        let t0 = base();
        let mut timer = CountdownTimer::new(2, "break", Duration::from_secs(100));
        timer.start(t0);
        timer.pause(t0 + Duration::from_secs(40));
        check(&timer);
        assert_eq!(timer.remaining, Duration::from_secs(60));
        // Time passes while paused: remaining must not shrink.
        assert_eq!(
            timer.effective_remaining(t0 + Duration::from_secs(500)),
            Duration::from_secs(60)
        );
        timer.start(t0 + Duration::from_secs(500));
        check(&timer);
        assert_eq!(
            timer.tick(t0 + Duration::from_secs(559)),
            TimerTick::Running
        );
        assert_eq!(timer.tick(t0 + Duration::from_secs(560)), TimerTick::Fired);
    }

    #[test]
    fn looping_timer_restarts() {
        let t0 = base();
        let mut timer = CountdownTimer::new(3, "loop", Duration::from_secs(10));
        timer.looping = true;
        timer.start(t0);
        assert_eq!(timer.tick(t0 + Duration::from_secs(10)), TimerTick::Looped);
        check(&timer);
        assert!(timer.running);
        assert_eq!(timer.remaining, Duration::from_secs(10));
        assert_eq!(timer.tick(t0 + Duration::from_secs(15)), TimerTick::Running);
        assert_eq!(timer.tick(t0 + Duration::from_secs(25)), TimerTick::Looped);
        check(&timer);
    }

    #[test]
    fn reset_and_restart_after_finish() {
        let t0 = base();
        let mut timer = CountdownTimer::new(4, "eggs", Duration::from_secs(5));
        timer.start(t0);
        assert_eq!(timer.tick(t0 + Duration::from_secs(5)), TimerTick::Fired);
        timer.reset();
        check(&timer);
        assert_eq!(timer.remaining, Duration::from_secs(5));
        timer.start(t0 + Duration::from_secs(100));
        check(&timer);
        assert!(!timer.finished);
        assert_eq!(
            timer.tick(t0 + Duration::from_secs(104)),
            TimerTick::Running
        );
        assert_eq!(
            timer.tick(t0 + Duration::from_secs(105)),
            TimerTick::Fired
        );
    }

    #[test]
    fn progress_is_bounded() {
        let t0 = base();
        let timer = CountdownTimer::new(5, "p", Duration::from_secs(10));
        assert_eq!(timer.progress(t0), 0.0);
        let mut timer = timer;
        timer.start(t0);
        let mid = timer.progress(t0 + Duration::from_secs(5));
        assert!((mid - 0.5).abs() < 0.01, "mid progress was {mid}");
        assert_eq!(timer.progress(t0 + Duration::from_secs(60)), 1.0);
    }

    #[test]
    fn projected_end_uses_wall_clock() {
        let t0 = base();
        let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let mut timer = CountdownTimer::new(6, "e", Duration::from_secs(30));
        assert_eq!(timer.projected_end(t0, wall), None);
        timer.start(t0);
        assert_eq!(
            timer.projected_end(t0, wall),
            Some(wall + Duration::from_secs(30))
        );
    }

    #[test]
    fn zero_total_is_clamped() {
        let timer = CountdownTimer::new(7, "zero", Duration::ZERO);
        check(&timer);
        assert_eq!(timer.total, CountdownTimer::MIN_TOTAL);
    }

    #[test]
    fn long_random_sequence_keeps_invariants() {
        let t0 = base();
        let mut timer = CountdownTimer::new(8, "chaos", Duration::from_millis(1_500));
        let mut now = t0;
        for step in 0..200u64 {
            now += Duration::from_millis(37 + (step * 13) % 90);
            match step % 7 {
                0 => timer.start(now),
                1 => timer.pause(now),
                2 => timer.tick(now),
                3 => timer.reset(),
                4 => timer.looping = !timer.looping,
                5 => timer.tick(now),
                _ => {
                    timer.pause(now);
                    timer.start(now);
                }
            }
            check(&timer);
        }
    }
}
