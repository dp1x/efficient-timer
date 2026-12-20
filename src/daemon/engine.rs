//! Pure timing engine: every state transition lives here, with no IO.
//!
//! The runtime in `daemon/mod.rs` feeds commands and ticks in, executes the
//! returned [`Effect`]s (audio, notifications, NTP queries) and publishes
//! snapshots. This split keeps the whole state machine deterministically
//! testable.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local};
use tracing::{debug, info, warn};

use crate::clock::{shift_system_time, ClockSource, JumpDetector, JumpDirection};
use crate::config::{Config, NtpConfig, NtpMode};
use crate::ntp::client::{NtpSample, ServerSpec};
use crate::ntp::sync::NtpSchedule;
use crate::timing::alarm::{Alarm, AlarmCheck, DEFAULT_GRACE};
use crate::timing::stopwatch::Stopwatch;
use crate::timing::timer::{CountdownTimer, TimerTick};

use super::snapshot::{
    AlarmView, AlertKind, AlertView, ClockView, Snapshot, StopwatchView, TimerView,
};

/// A wall-clock discontinuity larger than this is treated as sleep or clock change.
pub const JUMP_THRESHOLD: Duration = Duration::from_secs(2);
/// An NTP query that has not produced a result after this long is abandoned so the
/// clock state can never hang in `Syncing`.
pub const NTP_IN_FLIGHT_TIMEOUT: Duration = Duration::from_secs(10);
/// Snooze duration offered by the alert banner.
pub const SNOOZE: Duration = Duration::from_secs(5 * 60);

/// Side effects requested by the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    PlayAlert {
        sound: Option<PathBuf>,
        looping: bool,
    },
    PreviewSound(Option<PathBuf>),
    StopAudio,
    Notify {
        title: String,
        body: String,
    },
    StartNtp {
        server: ServerSpec,
    },
}

/// Alarm definition supplied by the UI.
#[derive(Debug, Clone, PartialEq)]
pub struct AlarmSpec {
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub days: [bool; 7],
    pub sound: Option<PathBuf>,
    pub snooze_minutes: u32,
    pub enabled: bool,
}

impl AlarmSpec {
    /// Build a runtime alarm from the spec.
    pub fn to_alarm(&self, id: u64) -> Alarm {
        let mut alarm = Alarm::new(
            id,
            self.hour,
            self.minute,
            self.label.clone(),
            self.days,
            self.sound.clone(),
            self.snooze_minutes,
        );
        alarm.enabled = self.enabled;
        alarm
    }
}

/// Commands accepted by the daemon.
#[derive(Debug, Clone)]
pub enum DaemonCommand {
    TimerAdd {
        name: String,
        total: Duration,
        looping: bool,
        sound: Option<PathBuf>,
        start: bool,
    },
    TimerStart(u64),
    TimerPause(u64),
    TimerReset(u64),
    TimerDelete(u64),
    TimerToggleLoop(u64),
    TimerSetSound(u64, Option<PathBuf>),
    AlarmAdd(AlarmSpec),
    AlarmUpdate {
        id: u64,
        spec: AlarmSpec,
    },
    AlarmSetEnabled(u64, bool),
    AlarmDelete(u64),
    StopwatchStart,
    StopwatchPause,
    StopwatchReset,
    StopwatchLap,
    AlertDismiss(u64),
    AlertDismissAll,
    AlertSnooze(u64),
    AlertSnoozeLatest,
    NtpSyncNow,
    NtpApplySettings(NtpConfig),
    NtpResult {
        server: String,
        result: Result<NtpSample, String>,
    },
    PreviewSound(Option<PathBuf>),
    TestNotification,
    RequestSnapshot,
    Shutdown,
}

/// An alert that is ringing and awaiting dismissal.
#[derive(Debug, Clone)]
pub struct ActiveAlert {
    pub id: u64,
    pub kind: AlertKind,
    pub source_id: u64,
    pub label: String,
    pub fired_at: DateTime<Local>,
}

/// The timing state machine.
pub struct Engine {
    timers: Vec<CountdownTimer>,
    alarms: Vec<Alarm>,
    stopwatch: Stopwatch,
    clock: ClockSource,
    alerts: Vec<ActiveAlert>,
    next_id: u64,
    jump: JumpDetector,
    schedule: NtpSchedule,
    ntp_in_flight: bool,
    /// When the in-flight NTP query was issued (for the timeout guard).
    ntp_started: Option<Instant>,
    started: Instant,
    ticks: u64,
}

impl Engine {
    pub fn new(config: &Config, now: Instant, wall: SystemTime) -> Self {
        // No NTP offset exists at startup, so the raw wall clock is the
        // corrected clock here (and keeps construction deterministic in tests).
        let now_local = DateTime::<Local>::from(wall);
        let mut alarms = Vec::new();
        let mut next_id = 1;
        for entry in &config.alarms {
            let mut alarm = entry.to_spec().to_alarm(next_id);
            next_id += 1;
            alarm.compute_next(now_local);
            alarms.push(alarm);
        }
        let clock = ClockSource::default();
        Self {
            timers: Vec::new(),
            alarms,
            stopwatch: Stopwatch::default(),
            clock,
            alerts: Vec::new(),
            next_id,
            jump: JumpDetector::new(now, wall),
            schedule: NtpSchedule::new(config.ntp.clone(), now),
            ntp_in_flight: false,
            ntp_started: None,
            started: now,
            ticks: 0,
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        id
    }

    fn local_now(&self, wall: SystemTime) -> DateTime<Local> {
        DateTime::<Local>::from(shift_system_time(wall, self.clock.offset_ms()))
    }

    fn timer_mut(&mut self, id: u64) -> Option<&mut CountdownTimer> {
        self.timers.iter_mut().find(|timer| timer.id == id)
    }

    fn alarm_mut(&mut self, id: u64) -> Option<&mut Alarm> {
        self.alarms.iter_mut().find(|alarm| alarm.id == id)
    }

    fn push_alert(
        &mut self,
        kind: AlertKind,
        source_id: u64,
        label: String,
        effects: &mut Vec<Effect>,
        sound: Option<PathBuf>,
        now_local: DateTime<Local>,
    ) {
        let id = self.alloc_id();
        self.alerts.push(ActiveAlert {
            id,
            kind,
            source_id,
            label: label.clone(),
            fired_at: now_local,
        });
        effects.push(Effect::PlayAlert {
            sound,
            looping: true,
        });
        effects.push(Effect::Notify {
            title: "Efficient Timer".to_string(),
            body: format!("{} finished: {label}", kind.label()),
        });
    }

    /// Drop alerts whose source was deleted. Returns true when the queue is
    /// now empty, meaning looping alert audio should stop.
    fn discard_alerts_for(&mut self, source_id: u64) -> bool {
        let before = self.alerts.len();
        self.alerts.retain(|alert| alert.source_id != source_id);
        self.alerts.len() != before && self.alerts.is_empty()
    }

    /// Snooze one alert: postpone its source and drop it from the queue.
    fn snooze_alert(
        &mut self,
        alert: ActiveAlert,
        now: Instant,
        wall: SystemTime,
        effects: &mut Vec<Effect>,
    ) {
        let now_local = self.local_now(wall);
        match alert.kind {
            AlertKind::Alarm => {
                if let Some(alarm) = self.alarm_mut(alert.source_id) {
                    alarm.snooze(now_local);
                }
            }
            AlertKind::Timer => {
                if let Some(timer) = self.timer_mut(alert.source_id) {
                    timer.total = timer.total.max(SNOOZE);
                    timer.remaining = SNOOZE;
                    timer.finished = false;
                    timer.start(now);
                }
            }
        }
        self.alerts.retain(|other| other.id != alert.id);
        if self.alerts.is_empty() {
            effects.push(Effect::StopAudio);
        }
    }

    /// Advance every time-dependent subsystem.
    pub fn tick(&mut self, now: Instant, wall: SystemTime) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.ticks = self.ticks.wrapping_add(1);

        // Sleep / clock-jump detection (monotonic vs wall clock).
        if let Some(info) = self.jump.check(now, wall, JUMP_THRESHOLD) {
            info!(
                discrepancy_ms = info.discrepancy_ms() as i64,
                "wall-clock discontinuity detected (sleep or clock change)"
            );
            if self.schedule.mode() != NtpMode::Off {
                self.clock.mark_stale();
                self.schedule.on_wake(now);
            }
            if info.direction() == JumpDirection::Backward {
                // A backward clock change can leave `next_fire` a day too far
                // out. Forward jumps (sleep) must not pre-recompute: check_due
                // decides between ringing inside the grace window and a miss.
                let now_local = self.local_now(wall);
                for alarm in &mut self.alarms {
                    alarm.compute_next(now_local);
                }
            }
        }

        // Countdown timers (monotonic).
        let mut fired_timers: Vec<(u64, Option<PathBuf>, String)> = Vec::new();
        let mut looped_sounds: Vec<Option<PathBuf>> = Vec::new();
        for timer in &mut self.timers {
            match timer.tick(now) {
                TimerTick::Fired => {
                    fired_timers.push((timer.id, timer.sound.clone(), timer.name.clone()))
                }
                TimerTick::Looped => looped_sounds.push(timer.sound.clone()),
                TimerTick::Idle | TimerTick::Running => {}
            }
        }
        for (source_id, sound, name) in fired_timers {
            let label = if name.trim().is_empty() {
                format!("Timer #{source_id}")
            } else {
                name
            };
            self.push_alert(
                AlertKind::Timer,
                source_id,
                label,
                &mut effects,
                sound,
                self.local_now(wall),
            );
        }
        if self.alerts.is_empty() {
            for sound in looped_sounds {
                effects.push(Effect::PlayAlert {
                    sound,
                    looping: false,
                });
            }
        }

        // Alarms (wall clock, DST-aware).
        let now_local = self.local_now(wall);
        let mut fired_alarms: Vec<(u64, Option<PathBuf>, String)> = Vec::new();
        for alarm in &mut self.alarms {
            match alarm.check_due(now_local, DEFAULT_GRACE) {
                AlarmCheck::Fired => {
                    fired_alarms.push((alarm.id, alarm.sound.clone(), alarm.label.clone()))
                }
                AlarmCheck::Missed => {
                    warn!(
                        alarm = %alarm.label,
                        enabled = alarm.enabled,
                        "alarm was missed while asleep"
                    )
                }
                AlarmCheck::Disabled | AlarmCheck::Waiting => {}
            }
        }
        for (source_id, sound, label) in fired_alarms {
            let label = if label.trim().is_empty() {
                format!("Alarm #{source_id}")
            } else {
                label
            };
            self.push_alert(
                AlertKind::Alarm,
                source_id,
                label,
                &mut effects,
                sound,
                now_local,
            );
        }

        // NTP polling. Abandon queries that never produced a result so the clock
        // state can never hang in `Syncing`.
        if let Some(started) = self.ntp_started {
            if now.saturating_duration_since(started) >= NTP_IN_FLIGHT_TIMEOUT {
                warn!("NTP query timed out without a result; resetting state");
                self.ntp_in_flight = false;
                self.ntp_started = None;
                self.clock.fail("NTP request timed out");
                self.schedule.on_result(now, false);
            }
        }
        if !self.ntp_in_flight && self.schedule.is_due(now) {
            self.start_ntp(now, &mut effects);
        }
        effects
    }

    fn start_ntp(&mut self, now: Instant, effects: &mut Vec<Effect>) {
        let spec = match self.schedule.config().server_spec() {
            Ok((host, port)) => ServerSpec::new(host, port),
            Err(message) => {
                self.clock.fail(message);
                self.schedule.on_result(now, false);
                return;
            }
        };
        self.ntp_in_flight = true;
        self.ntp_started = Some(now);
        self.schedule.mark_in_flight();
        self.clock.begin_sync();
        effects.push(Effect::StartNtp { server: spec });
    }

    /// Apply one command.
    pub fn handle(
        &mut self,
        command: DaemonCommand,
        now: Instant,
        wall: SystemTime,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        match command {
            DaemonCommand::TimerAdd {
                name,
                total,
                looping,
                sound,
                start,
            } => {
                let id = self.alloc_id();
                let mut timer = CountdownTimer::new(id, name, total);
                timer.looping = looping;
                timer.sound = sound;
                if start {
                    timer.start(now);
                }
                self.timers.push(timer);
            }
            DaemonCommand::TimerStart(id) => {
                if let Some(timer) = self.timer_mut(id) {
                    timer.start(now);
                }
            }
            DaemonCommand::TimerPause(id) => {
                if let Some(timer) = self.timer_mut(id) {
                    timer.pause(now);
                }
            }
            DaemonCommand::TimerReset(id) => {
                if let Some(timer) = self.timer_mut(id) {
                    timer.reset();
                }
            }
            DaemonCommand::TimerDelete(id) => {
                self.timers.retain(|timer| timer.id != id);
                if self.discard_alerts_for(id) {
                    effects.push(Effect::StopAudio);
                }
            }
            DaemonCommand::TimerToggleLoop(id) => {
                if let Some(timer) = self.timer_mut(id) {
                    timer.looping = !timer.looping;
                }
            }
            DaemonCommand::TimerSetSound(id, sound) => {
                if let Some(timer) = self.timer_mut(id) {
                    timer.sound = sound;
                }
            }
            DaemonCommand::AlarmAdd(spec) => {
                let id = self.alloc_id();
                let mut alarm = spec.to_alarm(id);
                alarm.compute_next(self.local_now(wall));
                self.alarms.push(alarm);
            }
            DaemonCommand::AlarmUpdate { id, spec } => {
                let now_local = self.local_now(wall);
                if let Some(slot) = self.alarms.iter_mut().find(|alarm| alarm.id == id) {
                    let mut replacement = spec.to_alarm(id);
                    replacement.last_fired_minute = slot.last_fired_minute;
                    replacement.compute_next(now_local);
                    *slot = replacement;
                }
            }
            DaemonCommand::AlarmSetEnabled(id, enabled) => {
                let now_local = self.local_now(wall);
                if let Some(alarm) = self.alarm_mut(id) {
                    alarm.set_enabled(enabled, now_local);
                }
            }
            DaemonCommand::AlarmDelete(id) => {
                self.alarms.retain(|alarm| alarm.id != id);
                if self.discard_alerts_for(id) {
                    effects.push(Effect::StopAudio);
                }
            }
            DaemonCommand::StopwatchStart => self.stopwatch.start(now),
            DaemonCommand::StopwatchPause => self.stopwatch.pause(now),
            DaemonCommand::StopwatchReset => self.stopwatch.reset(),
            DaemonCommand::StopwatchLap => {
                self.stopwatch.lap(now);
            }
            DaemonCommand::AlertDismiss(id) => {
                self.alerts.retain(|alert| alert.id != id);
                if self.alerts.is_empty() {
                    effects.push(Effect::StopAudio);
                }
            }
            DaemonCommand::AlertDismissAll => {
                self.alerts.clear();
                effects.push(Effect::StopAudio);
            }
            DaemonCommand::AlertSnooze(id) => {
                let alert = self.alerts.iter().find(|alert| alert.id == id).cloned();
                if let Some(alert) = alert {
                    self.snooze_alert(alert, now, wall, &mut effects);
                }
            }
            DaemonCommand::AlertSnoozeLatest => {
                // Newest first: alerts are appended in firing order. Used by the
                // tray while hidden, where the UI snapshot may be stale.
                let alert = self.alerts.last().cloned();
                if let Some(alert) = alert {
                    self.snooze_alert(alert, now, wall, &mut effects);
                }
            }
            DaemonCommand::NtpSyncNow => {
                // Off mode means zero network traffic; manual sync is refused there.
                if !self.ntp_in_flight && self.schedule.mode() != NtpMode::Off {
                    self.schedule.request_now(now);
                    self.start_ntp(now, &mut effects);
                }
            }
            DaemonCommand::NtpApplySettings(config) => {
                let mode = config.mode;
                self.schedule.configure(config, now);
                if mode == NtpMode::Off {
                    self.clock.set_off();
                }
            }
            DaemonCommand::NtpResult { server, result } => {
                if !self.ntp_in_flight {
                    // Duplicate or late reply (e.g. after the in-flight timeout):
                    // never apply one sample twice.
                    debug!(server = %server, "ignoring NTP result with no query in flight");
                    return effects;
                }
                self.ntp_in_flight = false;
                self.ntp_started = None;
                if self.schedule.mode() == NtpMode::Off {
                    // A late reply after the user disabled NTP: discard it.
                    return effects;
                }
                match result {
                    Ok(sample) => {
                        info!(
                            server = %server,
                            offset_ms = sample.offset_ms(),
                            rtt_ms = sample.rtt_ms(),
                            "NTP synchronization successful"
                        );
                        self.clock
                            .apply(sample.offset_ms(), sample.rtt_ms(), server, now, wall);
                        self.schedule.on_result(now, true);
                    }
                    Err(message) => {
                        warn!(server = %server, error = %message, "NTP synchronization failed");
                        self.clock.fail(message);
                        self.schedule.on_result(now, false);
                    }
                }
            }
            DaemonCommand::PreviewSound(sound) => effects.push(Effect::PreviewSound(sound)),
            DaemonCommand::TestNotification => effects.push(Effect::Notify {
                title: "Efficient Timer".to_string(),
                body: "Test notification: desktop alerts are working.".to_string(),
            }),
            DaemonCommand::RequestSnapshot | DaemonCommand::Shutdown => {}
        }
        effects
    }

    /// How long the runtime may sleep before the next interesting instant.
    pub fn next_wait(&self, now: Instant) -> Option<Duration> {
        let mut wait: Option<Duration> = None;
        let mut consider = |candidate: Duration| {
            wait = Some(match wait {
                Some(current) => current.min(candidate),
                None => candidate,
            });
        };
        for timer in &self.timers {
            if timer.running {
                consider(timer.effective_remaining(now));
            }
        }
        let now_local = self.local_now(SystemTime::now());
        for alarm in &self.alarms {
            if !alarm.enabled {
                continue;
            }
            if let Some(snooze) = alarm.snoozed_until {
                consider(
                    snooze
                        .signed_duration_since(now_local)
                        .to_std()
                        .unwrap_or_default(),
                );
                continue;
            }
            if let Some(next) = alarm.next_fire {
                consider(
                    next.signed_duration_since(now_local)
                        .to_std()
                        .unwrap_or_default(),
                );
            }
        }
        if self.ntp_in_flight {
            // A wake can re-arm the schedule while a query is still in flight.
            // Waiting on the schedule would spin at zero; wait for the result or
            // the in-flight timeout instead.
            let remaining = self
                .ntp_started
                .map(|started| {
                    NTP_IN_FLIGHT_TIMEOUT.saturating_sub(now.saturating_duration_since(started))
                })
                .unwrap_or(NTP_IN_FLIGHT_TIMEOUT);
            consider(remaining.min(Duration::from_secs(30)));
        } else if let Some(due) = self.schedule.due_in(now) {
            consider(due);
        }
        // Periodic re-check for sleep/wake while anything time-sensitive is armed.
        if !self.alarms.is_empty() || self.schedule.mode() != NtpMode::Off {
            consider(Duration::from_secs(30));
        }
        wait
    }

    /// Build the UI-facing snapshot.
    pub fn snapshot(&self, now: Instant) -> Snapshot {
        Snapshot {
            clock: ClockView {
                state: self.clock.state(),
                offset_ms: self.clock.offset_ms(),
                rtt_ms: self.clock.rtt_ms(),
                server: self.clock.server().map(str::to_string),
                last_sync_wall: self.clock.last_sync_wall(),
                last_error: self.clock.last_error().map(str::to_string),
            },
            timers: self
                .timers
                .iter()
                .map(|timer| TimerView {
                    id: timer.id,
                    name: timer.name.clone(),
                    total_ms: timer.total.as_millis() as u64,
                    remaining_ms: timer.remaining.as_millis() as u64,
                    anchor: timer.anchor,
                    running: timer.running,
                    looping: timer.looping,
                    finished: timer.finished,
                    sound: timer.sound.clone(),
                })
                .collect(),
            alarms: self
                .alarms
                .iter()
                .map(|alarm| AlarmView {
                    id: alarm.id,
                    enabled: alarm.enabled,
                    hour: alarm.hour,
                    minute: alarm.minute,
                    label: alarm.label.clone(),
                    days: alarm.repeat_days,
                    sound: alarm.sound.clone(),
                    snooze_minutes: alarm.snooze_minutes,
                    next_fire: alarm.next_fire,
                    snoozed_until: alarm.snoozed_until,
                })
                .collect(),
            stopwatch: StopwatchView {
                accumulated: self.stopwatch.accumulated(),
                anchor: self.stopwatch.anchor(),
                laps: self.stopwatch.laps().to_vec(),
            },
            alerts: self
                .alerts
                .iter()
                .map(|alert| AlertView {
                    id: alert.id,
                    kind: alert.kind,
                    source_id: alert.source_id,
                    label: alert.label.clone(),
                    fired_at: alert.fired_at,
                })
                .collect(),
            daemon_uptime: now.saturating_duration_since(self.started),
            ticks: self.ticks,
            generated_at: Some(now),
        }
    }

    /// Validate internal invariants. Used by tests and defensive assertions.
    pub fn check_invariants(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for timer in &self.timers {
            timer
                .invariant()
                .map_err(|err| format!("timer {}: {err}", timer.id))?;
            if !ids.insert(timer.id) {
                return Err(format!("duplicate id {}", timer.id));
            }
        }
        for alarm in &self.alarms {
            if alarm.hour > 23 || alarm.minute > 59 {
                return Err(format!("alarm {} has invalid time", alarm.id));
            }
            if alarm.snooze_minutes == 0 || alarm.snooze_minutes > 60 {
                return Err(format!("alarm {} has invalid snooze", alarm.id));
            }
            if !ids.insert(alarm.id) {
                return Err(format!("duplicate id {}", alarm.id));
            }
        }
        for alert in &self.alerts {
            if !ids.insert(alert.id) {
                return Err(format!("duplicate id {}", alert.id));
            }
            let source_exists = match alert.kind {
                AlertKind::Timer => self.timers.iter().any(|timer| timer.id == alert.source_id),
                AlertKind::Alarm => self.alarms.iter().any(|alarm| alarm.id == alert.source_id),
            };
            if !source_exists {
                return Err(format!("alert {} references a missing source", alert.id));
            }
        }
        Ok(())
    }

    // Read-only accessors for tests and the runtime.

    pub fn timers(&self) -> &[CountdownTimer] {
        &self.timers
    }

    pub fn alarms(&self) -> &[Alarm] {
        &self.alarms
    }

    pub fn alerts(&self) -> &[ActiveAlert] {
        &self.alerts
    }

    pub fn clock(&self) -> &ClockSource {
        &self.clock
    }

    pub fn schedule(&self) -> &NtpSchedule {
        &self.schedule
    }

    pub fn stopwatch_running(&self) -> bool {
        self.stopwatch.running()
    }

    pub fn ntp_in_flight(&self) -> bool {
        self.ntp_in_flight
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ntp::packet::ClockAdjustment;

    fn engine(config: &Config) -> Engine {
        Engine::new(config, Instant::now(), SystemTime::now())
    }

    fn timer_add(total: Duration, start: bool) -> DaemonCommand {
        DaemonCommand::TimerAdd {
            name: "test".into(),
            total,
            looping: false,
            sound: None,
            start,
        }
    }

    fn no_ntp_config() -> Config {
        let mut config = Config::default();
        config.ntp.mode = NtpMode::Off;
        config
    }

    #[test]
    fn timer_lifecycle_through_commands() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(60), true), now, wall);
        e.check_invariants().expect("valid after add");
        let id = e.timers()[0].id;
        assert!(e.timers()[0].running);
        e.handle(
            DaemonCommand::TimerPause(id),
            now + Duration::from_secs(10),
            wall,
        );
        e.check_invariants().expect("valid after pause");
        assert_eq!(e.timers()[0].remaining, Duration::from_secs(50));
        e.handle(
            DaemonCommand::TimerStart(id),
            now + Duration::from_secs(20),
            wall,
        );
        e.check_invariants().expect("valid after resume");
        e.handle(
            DaemonCommand::TimerReset(id),
            now + Duration::from_secs(21),
            wall,
        );
        e.check_invariants().expect("valid after reset");
        assert_eq!(e.timers()[0].remaining, Duration::from_secs(60));
        e.handle(DaemonCommand::TimerDelete(id), now, wall);
        assert!(e.timers().is_empty());
    }

    #[test]
    fn fired_timer_creates_alert_and_dismiss_stops_audio() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(5), true), now, wall);
        let effects = e.tick(now + Duration::from_secs(6), wall + Duration::from_secs(6));
        let played = effects
            .iter()
            .any(|effect| matches!(effect, Effect::PlayAlert { looping: true, .. }));
        assert!(played);
        assert_eq!(e.alerts().len(), 1);
        e.check_invariants().expect("valid after fire");
        let alert_id = e.alerts()[0].id;
        let effects = e.handle(DaemonCommand::AlertDismiss(alert_id), now, wall);
        assert_eq!(effects, vec![Effect::StopAudio]);
        assert!(e.alerts().is_empty());
    }

    #[test]
    fn alarm_fires_once_and_advances() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        let target = Local::now() + chrono::Duration::minutes(2);
        let spec = AlarmSpec {
            hour: target.hour() as u8,
            minute: target.minute() as u8,
            label: "meeting".into(),
            days: [true; 7],
            sound: None,
            snooze_minutes: 5,
            enabled: true,
        };
        e.handle(DaemonCommand::AlarmAdd(spec), now, wall);
        let next = e.alarms()[0].next_fire.expect("scheduled");
        let delta = (next - Local::now()).to_std().unwrap_or_default() + Duration::from_secs(1);
        let effects = e.tick(now + delta, wall + delta);
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, Effect::PlayAlert { .. })));
        assert_eq!(e.alerts().len(), 1);
        // Same instant again must not double-fire.
        let effects = e.tick(now + delta, wall + delta);
        assert!(!effects
            .iter()
            .any(|effect| matches!(effect, Effect::PlayAlert { .. })));
        assert_eq!(e.alerts().len(), 1);
        e.check_invariants().expect("valid after alarm");
    }

    #[test]
    fn stale_alarm_is_skipped() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        let target = Local::now() + chrono::Duration::minutes(2);
        let spec = AlarmSpec {
            hour: target.hour() as u8,
            minute: target.minute() as u8,
            label: "late".into(),
            days: [true; 7],
            sound: None,
            snooze_minutes: 5,
            enabled: true,
        };
        e.handle(DaemonCommand::AlarmAdd(spec), now, wall);
        let next = e.alarms()[0].next_fire.expect("scheduled");
        let delta =
            (next - Local::now()).to_std().unwrap_or_default() + Duration::from_secs(3600 * 3);
        let effects = e.tick(now + delta, wall + delta);
        assert!(!effects
            .iter()
            .any(|effect| matches!(effect, Effect::PlayAlert { .. })));
        assert!(e.alerts().is_empty());
        assert!(e.alarms()[0].next_fire.expect("rescheduled") > next);
    }

    #[test]
    fn sleep_jump_marks_ntp_stale_and_resyncs() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        let effects = e.tick(
            now + Duration::from_secs(1),
            wall + Duration::from_secs(3600),
        );
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, Effect::StartNtp { .. })));
        let state = e.clock().state();
        assert!(matches!(
            state,
            crate::clock::NtpState::Stale | crate::clock::NtpState::Syncing
        ));
    }

    #[test]
    fn ntp_result_applies_offset_and_clears_in_flight() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.tick(now + Duration::from_secs(5), wall + Duration::from_secs(5));
        let sample = NtpSample {
            adjustment: ClockAdjustment {
                offset_ms: 123.0,
                rtt_ms: 45.0,
            },
            measured_at: wall,
        };
        e.handle(
            DaemonCommand::NtpResult {
                server: "time.cloudflare.com".into(),
                result: Ok(sample),
            },
            now,
            wall,
        );
        assert_eq!(e.clock().offset_ms(), 123);
        assert_eq!(e.clock().rtt_ms(), 45);
        assert_eq!(e.clock().state(), crate::clock::NtpState::Synced);
    }

    #[test]
    fn ntp_failure_marks_clock_stale_after_prior_sync() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        let sample = NtpSample {
            adjustment: ClockAdjustment {
                offset_ms: 5.0,
                rtt_ms: 10.0,
            },
            measured_at: wall,
        };
        e.tick(now + Duration::from_secs(5), wall + Duration::from_secs(5));
        assert!(e.ntp_in_flight());
        e.handle(
            DaemonCommand::NtpResult {
                server: "srv".into(),
                result: Ok(sample),
            },
            now + Duration::from_secs(5),
            wall + Duration::from_secs(5),
        );
        assert_eq!(e.clock().state(), crate::clock::NtpState::Synced);
        // The next query is due after the base interval; arm it again.
        e.tick(
            now + Duration::from_secs(906),
            wall + Duration::from_secs(906),
        );
        assert!(e.ntp_in_flight());
        e.handle(
            DaemonCommand::NtpResult {
                server: "srv".into(),
                result: Err("timeout".into()),
            },
            now + Duration::from_secs(906),
            wall + Duration::from_secs(906),
        );
        assert_eq!(e.clock().state(), crate::clock::NtpState::Stale);
        assert_eq!(e.clock().last_error(), Some("timeout"));
    }

    #[test]
    fn ntp_query_times_out_instead_of_hanging_in_syncing() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        // The startup query becomes due after STARTUP_DELAY and is dispatched.
        let effects = e.tick(now + Duration::from_secs(5), wall + Duration::from_secs(5));
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, Effect::StartNtp { .. })));
        assert!(e.ntp_in_flight());
        assert_eq!(e.clock().state(), crate::clock::NtpState::Syncing);
        // No result ever arrives: the in-flight guard must reset the state.
        e.tick(
            now + Duration::from_secs(20),
            wall + Duration::from_secs(20),
        );
        assert!(!e.ntp_in_flight());
        assert_ne!(e.clock().state(), crate::clock::NtpState::Syncing);
        assert!(e.clock().last_error().is_some());
    }

    #[test]
    fn ntp_off_mode_clears_offset() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        let sample = NtpSample {
            adjustment: ClockAdjustment {
                offset_ms: 50.0,
                rtt_ms: 10.0,
            },
            measured_at: wall,
        };
        e.tick(now + Duration::from_secs(5), wall + Duration::from_secs(5));
        e.handle(
            DaemonCommand::NtpResult {
                server: "srv".into(),
                result: Ok(sample),
            },
            now + Duration::from_secs(5),
            wall + Duration::from_secs(5),
        );
        let ntp = no_ntp_config().ntp;
        e.handle(DaemonCommand::NtpApplySettings(ntp), now, wall);
        assert_eq!(e.clock().state(), crate::clock::NtpState::Off);
        assert_eq!(e.clock().offset_ms(), 0);
    }

    #[test]
    fn snooze_reschedules_alarm_and_timer() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        // Timer alert.
        e.handle(timer_add(Duration::from_secs(1), true), now, wall);
        e.tick(now + Duration::from_secs(2), wall + Duration::from_secs(2));
        assert_eq!(e.alerts().len(), 1);
        let alert_id = e.alerts()[0].id;
        e.handle(
            DaemonCommand::AlertSnooze(alert_id),
            now + Duration::from_secs(2),
            wall,
        );
        assert!(e.alerts().is_empty());
        assert!(e.timers()[0].running);
        assert_eq!(e.timers()[0].remaining, SNOOZE);
        e.check_invariants().expect("valid after snooze");
    }

    #[test]
    fn stopwatch_commands_and_laps() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(DaemonCommand::StopwatchStart, now, wall);
        assert!(e.stopwatch_running());
        e.handle(
            DaemonCommand::StopwatchLap,
            now + Duration::from_secs(1),
            wall,
        );
        e.handle(
            DaemonCommand::StopwatchLap,
            now + Duration::from_secs(3),
            wall,
        );
        let snapshot = e.snapshot(now + Duration::from_secs(3));
        assert_eq!(snapshot.stopwatch.laps.len(), 2);
        assert_eq!(snapshot.stopwatch.laps[1].split, Duration::from_secs(2));
        e.handle(
            DaemonCommand::StopwatchPause,
            now + Duration::from_secs(4),
            wall,
        );
        assert!(!e.stopwatch_running());
        e.handle(DaemonCommand::StopwatchReset, now, wall);
        assert!(e.snapshot(now).stopwatch.laps.is_empty());
    }

    #[test]
    fn snapshot_anchors_derive_live_remaining() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(60), true), now, wall);
        let snapshot = e.snapshot(now + Duration::from_secs(10));
        let view = &snapshot.timers[0];
        assert_eq!(
            view.remaining(now + Duration::from_secs(10)),
            Duration::from_secs(50)
        );
        assert!((view.progress(now + Duration::from_secs(30)) - 0.5).abs() < 0.01);
        assert_eq!(
            view.remaining(now + Duration::from_secs(90)),
            Duration::ZERO,
            "must saturate at zero"
        );
    }

    #[test]
    fn random_command_storm_keeps_invariants() {
        let mut e = engine(&Config::default());
        let mut now = Instant::now();
        let mut wall = SystemTime::now();
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        for step in 0..500u64 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            now += Duration::from_millis(10 + seed % 500);
            wall += Duration::from_millis(10 + seed % 500);
            let command = match seed % 12 {
                0 => timer_add(Duration::from_millis(1 + seed % 2000), step % 2 == 0),
                1 => e
                    .timers()
                    .first()
                    .map_or(DaemonCommand::StopwatchStart, |t| {
                        DaemonCommand::TimerStart(t.id)
                    }),
                2 => e
                    .timers()
                    .first()
                    .map_or(DaemonCommand::StopwatchPause, |t| {
                        DaemonCommand::TimerPause(t.id)
                    }),
                3 => e.timers().first().map_or(DaemonCommand::StopwatchLap, |t| {
                    DaemonCommand::TimerReset(t.id)
                }),
                4 => e
                    .timers()
                    .first()
                    .map_or(DaemonCommand::StopwatchReset, |t| {
                        DaemonCommand::TimerDelete(t.id)
                    }),
                5 => DaemonCommand::StopwatchStart,
                6 => DaemonCommand::StopwatchLap,
                7 => DaemonCommand::StopwatchPause,
                8 => {
                    let target = Local::now() + chrono::Duration::minutes((seed % 600) as i64);
                    DaemonCommand::AlarmAdd(AlarmSpec {
                        hour: target.hour() as u8,
                        minute: target.minute() as u8,
                        label: format!("a{step}"),
                        days: [seed.is_multiple_of(2); 7],
                        sound: None,
                        snooze_minutes: 5,
                        enabled: true,
                    })
                }
                9 => e
                    .alerts()
                    .first()
                    .map_or(DaemonCommand::AlertDismissAll, |a| {
                        DaemonCommand::AlertDismiss(a.id)
                    }),
                10 => e
                    .alarms()
                    .first()
                    .map_or(DaemonCommand::AlertDismissAll, |a| {
                        DaemonCommand::AlarmSetEnabled(a.id, seed.is_multiple_of(2))
                    }),
                _ => DaemonCommand::TimerToggleLoop(e.timers().first().map_or(1, |t| t.id)),
            };
            let effects = e.handle(command, now, wall);
            drop(effects);
            e.tick(now, wall);
            e.check_invariants()
                .unwrap_or_else(|err| panic!("step {step}: {err}"));
        }
        // Every alert must still reference a live source.
        e.handle(DaemonCommand::AlertDismissAll, now, wall);
        e.check_invariants().expect("valid at end");
    }

    #[test]
    fn next_wait_tracks_earliest_deadline() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(120), true), now, wall);
        let wait = e.next_wait(now).expect("timer deadline");
        assert!(wait <= Duration::from_secs(120));
        assert!(wait >= Duration::from_secs(119));
    }

    fn next_minute_spec(wall: SystemTime, label: &str, days: [bool; 7]) -> AlarmSpec {
        let base = DateTime::<Local>::from(wall);
        let target = base + chrono::Duration::minutes(1);
        AlarmSpec {
            hour: target.hour() as u8,
            minute: target.minute() as u8,
            label: label.into(),
            days,
            sound: None,
            snooze_minutes: 5,
            enabled: true,
        }
    }

    /// Wall-clock time from `wall` to `next` plus `extra`.
    fn sleep_past(wall: SystemTime, next: &DateTime<Local>, extra: Duration) -> Duration {
        let base = DateTime::<Local>::from(wall);
        (*next - base).to_std().unwrap_or_default() + extra
    }

    fn play_alert_count(effects: &[Effect]) -> usize {
        effects
            .iter()
            .filter(|effect| matches!(effect, Effect::PlayAlert { .. }))
            .count()
    }

    fn looped_chime_count(effects: &[Effect]) -> usize {
        effects
            .iter()
            .filter(|effect| matches!(effect, Effect::PlayAlert { looping: false, .. }))
            .count()
    }

    #[test]
    fn semi_automatic_mode_resyncs_after_sleep() {
        let mut config = Config::default();
        config.ntp.mode = NtpMode::SemiAutomatic;
        let mut e = engine(&config);
        let now = Instant::now();
        let wall = SystemTime::now();
        // Before the startup delay: only the wake path can arm a query.
        let effects = e.tick(
            now + Duration::from_secs(1),
            wall + Duration::from_secs(3600),
        );
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, Effect::StartNtp { .. })));
    }

    #[test]
    fn sleep_jump_within_grace_fires_late_alarm() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(
            DaemonCommand::AlarmAdd(next_minute_spec(wall, "late", [true; 7])),
            now,
            wall,
        );
        let next = e.alarms()[0].next_fire.expect("scheduled");
        let sleep = sleep_past(wall, &next, Duration::from_secs(10));
        // Monotonic advances one second while wall time advanced by the sleep.
        let effects = e.tick(now + Duration::from_secs(1), wall + sleep);
        assert_eq!(play_alert_count(&effects), 1);
        assert_eq!(e.alerts().len(), 1);
        assert!(e.alarms()[0].next_fire.expect("rescheduled") > next);
    }

    #[test]
    fn sleep_jump_beyond_grace_marks_missed_and_reschedules() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(
            DaemonCommand::AlarmAdd(next_minute_spec(wall, "missed", [true; 7])),
            now,
            wall,
        );
        let next = e.alarms()[0].next_fire.expect("scheduled");
        let effects = e.tick(
            now + Duration::from_secs(1),
            wall + Duration::from_secs(2 * 3600),
        );
        assert_eq!(play_alert_count(&effects), 0);
        assert!(e.alerts().is_empty());
        assert!(e.alarms()[0].next_fire.expect("rescheduled") > next);
    }

    #[test]
    fn missed_one_shot_alarm_is_disabled_by_engine() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(
            DaemonCommand::AlarmAdd(next_minute_spec(wall, "once", [false; 7])),
            now,
            wall,
        );
        e.tick(
            now + Duration::from_secs(1),
            wall + Duration::from_secs(2 * 3600),
        );
        assert!(!e.alarms()[0].enabled);
        assert!(e.alarms()[0].next_fire.is_none());
        e.check_invariants().expect("valid after missed one-shot");
    }

    #[test]
    fn three_timers_change_independently() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(10), true), now, wall);
        e.handle(timer_add(Duration::from_secs(20), true), now, wall);
        e.handle(timer_add(Duration::from_secs(30), false), now, wall);
        let ids: Vec<u64> = e.timers().iter().map(|timer| timer.id).collect();
        assert_eq!(ids.len(), 3);

        e.handle(
            DaemonCommand::TimerPause(ids[1]),
            now + Duration::from_secs(5),
            wall,
        );
        assert_eq!(e.timers()[1].remaining, Duration::from_secs(15));

        e.tick(
            now + Duration::from_secs(11),
            wall + Duration::from_secs(11),
        );
        assert_eq!(e.alerts().len(), 1);
        assert_eq!(e.alerts()[0].source_id, ids[0]);
        assert_eq!(e.timers()[1].remaining, Duration::from_secs(15));
        assert!(!e.timers()[2].running);

        e.handle(
            DaemonCommand::TimerStart(ids[1]),
            now + Duration::from_secs(12),
            wall,
        );
        e.handle(
            DaemonCommand::TimerStart(ids[2]),
            now + Duration::from_secs(12),
            wall,
        );
        e.tick(
            now + Duration::from_secs(28),
            wall + Duration::from_secs(28),
        );
        assert_eq!(e.alerts().len(), 2);
        assert!(e.timers()[2].running);
        e.tick(
            now + Duration::from_secs(43),
            wall + Duration::from_secs(43),
        );
        assert_eq!(e.alerts().len(), 3);
    }

    #[test]
    fn delete_one_timer_keeps_its_siblings_and_ids() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(10), true), now, wall);
        e.handle(timer_add(Duration::from_secs(20), true), now, wall);
        e.handle(timer_add(Duration::from_secs(30), true), now, wall);
        let ids: Vec<u64> = e.timers().iter().map(|timer| timer.id).collect();
        e.handle(DaemonCommand::TimerDelete(ids[1]), now, wall);
        let remaining: Vec<u64> = e.timers().iter().map(|timer| timer.id).collect();
        assert_eq!(remaining, [ids[0], ids[2]]);
        assert!(e.timers().iter().all(|timer| timer.running));
        e.check_invariants().expect("siblings intact");
    }

    #[test]
    fn snooze_affects_only_the_alerted_timer() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(1), true), now, wall);
        e.handle(timer_add(Duration::from_secs(1), true), now, wall);
        e.tick(now + Duration::from_secs(2), wall + Duration::from_secs(2));
        assert_eq!(e.alerts().len(), 2);
        let first = e.alerts()[0].id;
        let effects = e.handle(
            DaemonCommand::AlertSnooze(first),
            now + Duration::from_secs(2),
            wall,
        );
        assert!(effects.is_empty(), "another alert is still ringing");
        assert_eq!(e.alerts().len(), 1);
        assert!(e.timers()[0].running);
        assert_eq!(e.timers()[0].remaining, SNOOZE);
        assert!(e.timers()[1].finished);
        assert!(!e.timers()[1].running);
        e.check_invariants().expect("valid after snooze");
    }

    #[test]
    fn looping_timer_defers_its_chime_while_another_alert_is_active() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(1), true), now, wall);
        e.handle(
            DaemonCommand::TimerAdd {
                name: "loop".into(),
                total: Duration::from_secs(1),
                looping: true,
                sound: None,
                start: true,
            },
            now,
            wall,
        );
        // Both hit zero at one second: the alert wins, the loop stays silent.
        let effects = e.tick(now + Duration::from_secs(2), wall + Duration::from_secs(2));
        assert_eq!(e.alerts().len(), 1);
        assert_eq!(looped_chime_count(&effects), 0);
        let effects = e.tick(now + Duration::from_secs(3), wall + Duration::from_secs(3));
        assert_eq!(looped_chime_count(&effects), 0);
        // Dismissing the alert lets the next loop chime.
        let alert = e.alerts()[0].id;
        e.handle(
            DaemonCommand::AlertDismiss(alert),
            now + Duration::from_secs(3),
            wall,
        );
        let effects = e.tick(now + Duration::from_secs(4), wall + Duration::from_secs(4));
        assert_eq!(looped_chime_count(&effects), 1);
    }

    #[test]
    fn two_alarms_in_the_same_minute_both_fire_once() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(
            DaemonCommand::AlarmAdd(next_minute_spec(wall, "a", [true; 7])),
            now,
            wall,
        );
        e.handle(
            DaemonCommand::AlarmAdd(next_minute_spec(wall, "b", [true; 7])),
            now,
            wall,
        );
        let next = e.alarms()[0].next_fire.expect("scheduled");
        assert!(e.alarms()[1].next_fire == e.alarms()[0].next_fire);
        let sleep = sleep_past(wall, &next, Duration::from_secs(1));
        let effects = e.tick(now + Duration::from_secs(1), wall + sleep);
        assert_eq!(play_alert_count(&effects), 2);
        assert_eq!(e.alerts().len(), 2);
        // A second tick in the same minute must not refire either alarm.
        let effects = e.tick(
            now + Duration::from_secs(2),
            wall + sleep + Duration::from_secs(1),
        );
        assert_eq!(play_alert_count(&effects), 0);
        assert_eq!(e.alerts().len(), 2);
    }

    #[test]
    fn snooze_then_tick_in_the_same_minute_does_not_refire() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(
            DaemonCommand::AlarmAdd(next_minute_spec(wall, "s", [true; 7])),
            now,
            wall,
        );
        let next = e.alarms()[0].next_fire.expect("scheduled");
        let sleep = sleep_past(wall, &next, Duration::from_secs(1));
        e.tick(now + Duration::from_secs(1), wall + sleep);
        assert_eq!(e.alerts().len(), 1);
        let alert = e.alerts()[0].id;
        e.handle(
            DaemonCommand::AlertSnooze(alert),
            now + Duration::from_secs(1),
            wall + sleep,
        );
        assert!(e.alerts().is_empty());
        let effects = e.tick(
            now + Duration::from_secs(2),
            wall + sleep + Duration::from_secs(2),
        );
        assert_eq!(play_alert_count(&effects), 0);
        assert!(e.alarms()[0].snoozed_until.is_some());
    }

    #[test]
    fn backward_jump_recomputes_alarm_to_earlier_occurrence() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(
            DaemonCommand::AlarmAdd(next_minute_spec(wall, "back", [true; 7])),
            now,
            wall,
        );
        let next = e.alarms()[0].next_fire.expect("scheduled");
        // A two-hour sleep misses the alarm and reschedules it for tomorrow.
        e.tick(
            now + Duration::from_secs(1),
            wall + Duration::from_secs(2 * 3600),
        );
        let after_miss = e.alarms()[0].next_fire.expect("rescheduled");
        assert!(after_miss > next);
        // The clock is corrected backwards: the alarm returns to its original
        // occurrence instead of waiting a day.
        e.tick(now + Duration::from_secs(2), wall - Duration::from_secs(30));
        assert_eq!(e.alarms()[0].next_fire, Some(next));
    }

    #[test]
    fn backward_clock_jump_then_forward_does_not_refire_within_grace() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(
            DaemonCommand::AlarmAdd(next_minute_spec(wall, "jump", [true; 7])),
            now,
            wall,
        );
        let next = e.alarms()[0].next_fire.expect("scheduled");
        let fire = sleep_past(wall, &next, Duration::from_secs(1));
        e.tick(now + Duration::from_secs(1), wall + fire);
        assert_eq!(e.alerts().len(), 1);
        // Backward jump of two minutes, then forward into the same fired minute.
        e.tick(
            now + Duration::from_secs(2),
            wall + fire - Duration::from_secs(120),
        );
        let effects = e.tick(
            now + Duration::from_secs(3),
            wall + fire - Duration::from_secs(30),
        );
        assert_eq!(play_alert_count(&effects), 0);
        assert_eq!(e.alerts().len(), 1);
    }

    #[test]
    fn next_wait_is_not_zero_while_ntp_in_flight_after_wake() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        let effects = e.tick(now + Duration::from_secs(5), wall + Duration::from_secs(5));
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, Effect::StartNtp { .. })));
        assert!(e.ntp_in_flight());
        // Wake re-arms the schedule while the query is still in flight.
        e.tick(
            now + Duration::from_secs(6),
            wall + Duration::from_secs(3606),
        );
        assert!(e.ntp_in_flight());
        let wait = e.next_wait(now + Duration::from_secs(6)).expect("deadline");
        assert!(wait > Duration::ZERO, "must not busy-spin");
        assert!(wait <= NTP_IN_FLIGHT_TIMEOUT);
    }

    #[test]
    fn duplicate_ntp_result_is_ignored() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.tick(now + Duration::from_secs(5), wall + Duration::from_secs(5));
        let sample = NtpSample {
            adjustment: ClockAdjustment {
                offset_ms: 123.0,
                rtt_ms: 45.0,
            },
            measured_at: wall,
        };
        e.handle(
            DaemonCommand::NtpResult {
                server: "srv".into(),
                result: Ok(sample),
            },
            now + Duration::from_secs(5),
            wall + Duration::from_secs(5),
        );
        assert_eq!(e.clock().offset_ms(), 123);
        let duplicate = NtpSample {
            adjustment: ClockAdjustment {
                offset_ms: 999.0,
                rtt_ms: 1.0,
            },
            measured_at: wall,
        };
        e.handle(
            DaemonCommand::NtpResult {
                server: "srv".into(),
                result: Ok(duplicate),
            },
            now + Duration::from_secs(5),
            wall + Duration::from_secs(5),
        );
        assert_eq!(e.clock().offset_ms(), 123);
    }

    #[test]
    fn late_ntp_result_after_timeout_is_ignored() {
        let mut e = engine(&Config::default());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.tick(now + Duration::from_secs(5), wall + Duration::from_secs(5));
        assert!(e.ntp_in_flight());
        // Let the in-flight timeout expire.
        e.tick(
            now + Duration::from_secs(20),
            wall + Duration::from_secs(20),
        );
        assert!(!e.ntp_in_flight());
        let failures = e.schedule().consecutive_failures();
        let interval = e.schedule().current_interval();
        let sample = NtpSample {
            adjustment: ClockAdjustment {
                offset_ms: 250.0,
                rtt_ms: 10.0,
            },
            measured_at: wall,
        };
        e.handle(
            DaemonCommand::NtpResult {
                server: "srv".into(),
                result: Ok(sample),
            },
            now + Duration::from_secs(20),
            wall + Duration::from_secs(20),
        );
        assert_ne!(e.clock().state(), crate::clock::NtpState::Synced);
        assert_eq!(e.clock().offset_ms(), 0);
        assert_eq!(e.schedule().consecutive_failures(), failures);
        assert_eq!(e.schedule().current_interval(), interval);
    }

    #[test]
    fn alert_snooze_latest_snoozes_newest_alert() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(1), true), now, wall);
        e.handle(timer_add(Duration::from_secs(1), true), now, wall);
        e.tick(now + Duration::from_secs(2), wall + Duration::from_secs(2));
        assert_eq!(e.alerts().len(), 2);
        let older = e.alerts()[0].source_id;
        let newest = e.alerts()[1].source_id;
        e.handle(
            DaemonCommand::AlertSnoozeLatest,
            now + Duration::from_secs(2),
            wall,
        );
        assert_eq!(e.alerts().len(), 1);
        assert_eq!(e.alerts()[0].source_id, older);
        let newest_timer = e
            .timers()
            .iter()
            .find(|timer| timer.id == newest)
            .expect("newest timer");
        assert!(newest_timer.running);
        assert_eq!(newest_timer.remaining, SNOOZE);
        let older_timer = e
            .timers()
            .iter()
            .find(|timer| timer.id == older)
            .expect("older timer");
        assert!(older_timer.finished);
    }

    #[test]
    fn alert_dismiss_all_clears_every_alert_and_stops_audio() {
        let mut e = engine(&no_ntp_config());
        let now = Instant::now();
        let wall = SystemTime::now();
        e.handle(timer_add(Duration::from_secs(1), true), now, wall);
        e.handle(timer_add(Duration::from_secs(1), true), now, wall);
        e.tick(now + Duration::from_secs(2), wall + Duration::from_secs(2));
        assert_eq!(e.alerts().len(), 2);
        let effects = e.handle(
            DaemonCommand::AlertDismissAll,
            now + Duration::from_secs(2),
            wall,
        );
        assert!(e.alerts().is_empty());
        assert_eq!(effects, vec![Effect::StopAudio]);
        e.check_invariants().expect("valid after dismiss all");
    }

    use chrono::Timelike;
}
