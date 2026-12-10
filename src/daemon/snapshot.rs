//! Read-only views sent from the timing daemon to the UI.
//!
//! Snapshots carry *anchors* (`Instant` + captured value) instead of pre-computed
//! countdowns, so the UI can derive live values every frame without the daemon
//! having to publish at 60 Hz.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local};

use crate::clock::NtpState;
use crate::timing::stopwatch::Lap;

/// Full daemon state at one point in time.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub clock: ClockView,
    pub timers: Vec<TimerView>,
    pub alarms: Vec<AlarmView>,
    pub stopwatch: StopwatchView,
    pub alerts: Vec<AlertView>,
    pub daemon_uptime: Duration,
    pub ticks: u64,
    pub generated_at: Option<Instant>,
}

/// NTP-corrected clock status.
#[derive(Debug, Clone, Default)]
pub struct ClockView {
    pub state: NtpState,
    pub offset_ms: i64,
    pub rtt_ms: u64,
    pub server: Option<String>,
    pub last_sync_wall: Option<SystemTime>,
    pub last_error: Option<String>,
}

/// Live view of one countdown timer.
#[derive(Debug, Clone)]
pub struct TimerView {
    pub id: u64,
    pub name: String,
    pub total_ms: u64,
    /// Remaining time captured at `anchor`.
    pub remaining_ms: u64,
    pub anchor: Option<Instant>,
    pub running: bool,
    pub looping: bool,
    pub finished: bool,
    pub sound: Option<PathBuf>,
}

impl TimerView {
    /// Remaining time at `now`.
    pub fn remaining(&self, now: Instant) -> Duration {
        let base = Duration::from_millis(self.remaining_ms);
        match self.anchor {
            Some(anchor) if self.running => {
                base.saturating_sub(now.saturating_duration_since(anchor))
            }
            _ => base,
        }
    }

    /// Fraction elapsed in `[0.0, 1.0]`.
    pub fn progress(&self, now: Instant) -> f32 {
        let total = self.total_ms as f32 / 1000.0;
        if total <= 0.0 {
            return 1.0;
        }
        1.0 - (self.remaining(now).as_secs_f32() / total).clamp(0.0, 1.0)
    }
}

/// Live view of one alarm.
#[derive(Debug, Clone)]
pub struct AlarmView {
    pub id: u64,
    pub enabled: bool,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub days: [bool; 7],
    pub sound: Option<PathBuf>,
    pub snooze_minutes: u32,
    pub next_fire: Option<DateTime<Local>>,
    pub snoozed_until: Option<DateTime<Local>>,
}

/// Live view of the stopwatch.
#[derive(Debug, Clone, Default)]
pub struct StopwatchView {
    pub accumulated: Duration,
    pub anchor: Option<Instant>,
    pub laps: Vec<Lap>,
}

impl StopwatchView {
    pub fn running(&self) -> bool {
        self.anchor.is_some()
    }

    /// Elapsed time at `now`.
    pub fn elapsed(&self, now: Instant) -> Duration {
        match self.anchor {
            Some(anchor) => self.accumulated + now.saturating_duration_since(anchor),
            None => self.accumulated,
        }
    }

    /// Fastest recorded split.
    pub fn fastest_lap(&self) -> Option<Duration> {
        self.laps.iter().map(|lap| lap.split).min()
    }

    /// Export laps as CSV (header + one line per lap, milliseconds integers).
    pub fn to_csv(&self) -> String {
        let mut out = String::from("lap,split_ms,total_ms\n");
        for lap in &self.laps {
            out.push_str(&format!(
                "{},{},{}\n",
                lap.index,
                lap.split.as_millis(),
                lap.total.as_millis()
            ));
        }
        out
    }
}

/// Which subsystem produced an alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    Timer,
    Alarm,
}

impl AlertKind {
    pub fn label(self) -> &'static str {
        match self {
            AlertKind::Timer => "TIMER",
            AlertKind::Alarm => "ALARM",
        }
    }
}

/// An alert that is currently ringing and awaiting dismiss/snooze.
#[derive(Debug, Clone)]
pub struct AlertView {
    pub id: u64,
    pub kind: AlertKind,
    pub source_id: u64,
    pub label: String,
    pub fired_at: DateTime<Local>,
}
