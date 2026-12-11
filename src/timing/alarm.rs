//! Wall-clock alarms with DST-aware scheduling, snooze and sleep recovery.
//!
//! Scheduling resolves local wall times through `chrono`'s timezone database:
//! - ambiguous times (fall-back hour) choose the earliest occurrence,
//! - non-existent times (spring-forward gap) slide forward by one hour,
//! - a missed alarm older than the grace window is skipped, never fired stale.

use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, LocalResult, NaiveDateTime, TimeZone};

pub type AlarmId = u64;

/// Grace window: an alarm more overdue than this is considered missed.
pub const DEFAULT_GRACE: Duration = Duration::from_secs(90);

/// What happened when an alarm was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmCheck {
    /// Alarm is disabled.
    Disabled,
    /// Not due yet (or snoozed).
    Waiting,
    /// Just fired.
    Fired,
    /// Was due long ago (system slept): skipped, then rescheduled or disabled.
    Missed,
}

/// Resolve a naive local time to a real instant in `tz`.
fn resolve_local<Tz: TimeZone>(tz: &Tz, naive: NaiveDateTime) -> Option<DateTime<Tz>> {
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Some(dt),
        LocalResult::Ambiguous(earliest, latest) => Some(earliest.min(latest)),
        LocalResult::None => {
            // Spring-forward gap: the wall time does not exist on this day.
            // Slide forward one hour so the alarm still rings that morning.
            let shifted = naive + chrono::Duration::hours(1);
            match tz.from_local_datetime(&shifted) {
                LocalResult::Single(dt) => Some(dt),
                LocalResult::Ambiguous(a, b) => Some(a.min(b)),
                LocalResult::None => None,
            }
        }
    }
}

/// Next occurrence of `hour:minute` strictly after `after`.
///
/// `days` is Monday-first; all-`false` means every day (callers treat such alarms
/// as one-shot and disable them after firing). Returns `None` only if no
/// occurrence exists within the next 9 days (cannot happen for valid inputs).
pub fn next_occurrence<Tz: TimeZone>(
    tz: &Tz,
    after: DateTime<Tz>,
    hour: u8,
    minute: u8,
    days: &[bool; 7],
) -> Option<DateTime<Tz>> {
    let hour = u32::from(hour.min(23));
    let minute = u32::from(minute.min(59));
    let any_day = days.iter().any(|d| *d);
    let start = after.date_naive();
    for add in 0..=8u64 {
        let date = start + Days::new(add);
        let weekday = date.weekday().num_days_from_monday() as usize;
        if any_day && !days[weekday] {
            continue;
        }
        let Some(naive) = date.and_hms_opt(hour, minute, 0) else {
            continue;
        };
        if let Some(dt) = resolve_local(tz, naive) {
            if dt > after {
                return Some(dt);
            }
        }
    }
    None
}

/// Epoch minute of an instant, used to guarantee a single fire per minute.
pub fn epoch_minute(time: &DateTime<Local>) -> i64 {
    time.timestamp().div_euclid(60)
}

/// A scheduled alarm.
///
/// Invariants: `enabled` implies a computed `next_fire` (unless snoozed or just
/// waiting for the next tick), `hour <= 23`, `minute <= 59`.
#[derive(Debug, Clone)]
pub struct Alarm {
    pub id: AlarmId,
    pub enabled: bool,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    /// Monday-first repeat days; all false means one-shot.
    pub repeat_days: [bool; 7],
    pub sound: Option<PathBuf>,
    pub snooze_minutes: u32,
    pub next_fire: Option<DateTime<Local>>,
    pub snoozed_until: Option<DateTime<Local>>,
    /// Epoch minute of the last fire, to prevent double-firing.
    pub last_fired_minute: Option<i64>,
}

impl Alarm {
    pub fn new(
        id: AlarmId,
        hour: u8,
        minute: u8,
        label: impl Into<String>,
        repeat_days: [bool; 7],
        sound: Option<PathBuf>,
        snooze_minutes: u32,
    ) -> Self {
        Self {
            id,
            enabled: true,
            hour: hour.min(23),
            minute: minute.min(59),
            label: label.into(),
            repeat_days,
            sound,
            snooze_minutes: snooze_minutes.clamp(1, 60),
            next_fire: None,
            snoozed_until: None,
            last_fired_minute: None,
        }
    }

    /// A one-shot alarm (no repeat days).
    pub fn is_one_shot(&self) -> bool {
        self.repeat_days.iter().all(|day| !day)
    }

    /// Recompute `next_fire` from `now`.
    pub fn compute_next(&mut self, now: DateTime<Local>) {
        self.next_fire = if self.enabled {
            next_occurrence(&Local, now, self.hour, self.minute, &self.repeat_days)
        } else {
            None
        };
    }

    /// Check the alarm against `now` and advance its state machine.
    pub fn check_due(&mut self, now: DateTime<Local>, grace: Duration) -> AlarmCheck {
        if !self.enabled {
            return AlarmCheck::Disabled;
        }
        if let Some(snooze_at) = self.snoozed_until {
            if now < snooze_at {
                return AlarmCheck::Waiting;
            }
            let late = now
                .signed_duration_since(snooze_at)
                .to_std()
                .unwrap_or_default();
            self.snoozed_until = None;
            if late > grace {
                // The snooze expired while the system slept: a hours-late ring
                // is a miss, not an alert.
                self.miss(now);
                return AlarmCheck::Missed;
            }
            self.last_fired_minute = Some(epoch_minute(&now));
            if self.is_one_shot() {
                self.enabled = false;
                self.next_fire = None;
            } else {
                self.compute_next(now);
            }
            return AlarmCheck::Fired;
        }
        let Some(next) = self.next_fire else {
            self.compute_next(now);
            return AlarmCheck::Waiting;
        };
        if now < next {
            return AlarmCheck::Waiting;
        }
        let late = now.signed_duration_since(next).to_std().unwrap_or_default();
        let scheduled_minute = epoch_minute(&next);
        if late > grace {
            self.miss(now);
            return AlarmCheck::Missed;
        }
        if self.last_fired_minute == Some(scheduled_minute) {
            self.compute_next(now);
            return AlarmCheck::Waiting;
        }
        self.last_fired_minute = Some(scheduled_minute);
        if self.is_one_shot() {
            self.enabled = false;
            self.next_fire = None;
        } else {
            self.compute_next(now);
        }
        AlarmCheck::Fired
    }

    /// A scheduled occurrence was slept through: one-shots are spent, repeating
    /// alarms move on to their next occurrence.
    fn miss(&mut self, now: DateTime<Local>) {
        if self.is_one_shot() {
            self.enabled = false;
            self.next_fire = None;
        } else {
            self.compute_next(now);
        }
    }

    /// Postpone the next alert by the configured snooze duration.
    pub fn snooze(&mut self, now: DateTime<Local>) {
        let minutes = i64::from(self.snooze_minutes.clamp(1, 60));
        self.snoozed_until = Some(now + chrono::Duration::minutes(minutes));
        self.enabled = true;
    }

    /// Enable or disable, rescheduling accordingly.
    pub fn set_enabled(&mut self, enabled: bool, now: DateTime<Local>) {
        self.enabled = enabled;
        self.snoozed_until = None;
        if enabled {
            self.compute_next(now);
        } else {
            self.next_fire = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Offset, Timelike};
    use chrono_tz::America::{New_York, Santiago};
    use chrono_tz::Australia::{Lord_Howe, Sydney};

    fn ny(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<chrono_tz::Tz> {
        New_York
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .earliest()
            .expect("valid NY time")
    }

    fn sydney(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<chrono_tz::Tz> {
        Sydney
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .earliest()
            .expect("valid Sydney time")
    }

    fn lord_howe(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<chrono_tz::Tz> {
        Lord_Howe
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .earliest()
            .expect("valid Lord Howe time")
    }

    fn santiago(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<chrono_tz::Tz> {
        Santiago
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .earliest()
            .expect("valid Santiago time")
    }

    #[test]
    fn next_occurrence_today_when_ahead() {
        let after = ny(2026, 12, 10, 12, 0);
        let next = next_occurrence(&New_York, after, 7, 0, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-12-11");
        assert_eq!(next.format("%H:%M").to_string(), "07:00");
    }

    #[test]
    fn next_occurrence_same_day_when_still_ahead() {
        let after = ny(2026, 12, 10, 6, 0);
        let next = next_occurrence(&New_York, after, 7, 0, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-12-10");
        assert_eq!(next.format("%H:%M").to_string(), "07:00");
    }

    #[test]
    fn next_occurrence_respects_weekdays() {
        // 2026-12-13 is a Sunday; Monday-only alarm must land on 2026-12-14.
        let sunday = ny(2026, 12, 13, 12, 0);
        assert_eq!(sunday.date_naive().to_string(), "2026-12-13");
        let monday_only = [true, false, false, false, false, false, false];
        let next = next_occurrence(&New_York, sunday, 7, 0, &monday_only).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-12-14");
    }

    #[test]
    fn next_occurrence_crosses_midnight() {
        let after = ny(2026, 12, 10, 23, 59);
        let next = next_occurrence(&New_York, after, 0, 5, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-12-11");
        assert_eq!(next.format("%H:%M").to_string(), "00:05");
    }

    #[test]
    fn dst_spring_forward_gap_slides_forward() {
        // US DST starts 2027-03-14; 02:30 does not exist in New York.
        let after = ny(2027, 3, 14, 0, 0);
        let next = next_occurrence(&New_York, after, 2, 30, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2027-03-14");
        assert_eq!(next.format("%H:%M").to_string(), "03:30");
        assert_eq!(next.offset().fix().local_minus_utc(), -4 * 3600);
    }

    #[test]
    fn dst_fall_back_ambiguous_chooses_earliest() {
        // US DST ends 2026-11-01; 01:30 happens twice in New York.
        let after = ny(2026, 11, 1, 0, 0);
        let next = next_occurrence(&New_York, after, 1, 30, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-11-01");
        assert_eq!(next.format("%H:%M").to_string(), "01:30");
        assert_eq!(next.offset().fix().local_minus_utc(), -4 * 3600);
    }

    #[test]
    fn second_ambiguous_occurrence_is_never_scheduled() {
        // After the earliest 01:30 the repeated 01:30 EST is skipped: the next
        // occurrence is the following day.
        let first = ny(2026, 11, 1, 1, 30);
        let next = next_occurrence(&New_York, first, 1, 30, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-11-02");
    }

    #[test]
    fn southern_hemisphere_dst_spring_forward() {
        // Sydney DST begins 2026-10-04 at 02:00 -> 03:00; 02:30 does not exist.
        let after = sydney(2026, 10, 4, 0, 0);
        let next = next_occurrence(&Sydney, after, 2, 30, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-10-04");
        assert_eq!(next.format("%H:%M").to_string(), "03:30");
        assert_eq!(next.offset().fix().local_minus_utc(), 11 * 3600);
    }

    #[test]
    fn half_hour_dst_shift() {
        // Lord Howe shifts by 30 minutes: 2026-10-04 02:00 -> 02:30, so 02:15
        // does not exist and slides forward one hour.
        let after = lord_howe(2026, 10, 4, 0, 0);
        let next = next_occurrence(&Lord_Howe, after, 2, 15, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-10-04");
        assert_eq!(next.format("%H:%M").to_string(), "03:15");
        assert_eq!(next.offset().fix().local_minus_utc(), 11 * 3600);
    }

    #[test]
    fn midnight_dst_transition() {
        // Santiago DST begins 2026-09-06 at 00:00 -> 01:00; 00:30 does not exist.
        let after = santiago(2026, 9, 5, 23, 0);
        let next = next_occurrence(&Santiago, after, 0, 30, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2026-09-06");
        assert_eq!(next.format("%H:%M").to_string(), "01:30");
        assert_eq!(next.offset().fix().local_minus_utc(), -3 * 3600);
    }

    #[test]
    fn leap_day_and_year_boundary() {
        // 2028 is a leap year: after 2028-02-28 noon the next 07:00 is Feb 29.
        let after = ny(2028, 2, 28, 12, 0);
        let next = next_occurrence(&New_York, after, 7, 0, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2028-02-29");
        // Year boundary: Dec 31 23:59 -> Jan 1 00:05.
        let after = ny(2026, 12, 31, 23, 59);
        let next = next_occurrence(&New_York, after, 0, 5, &[false; 7]).expect("next");
        assert_eq!(next.date_naive().to_string(), "2027-01-01");
        assert_eq!(next.format("%H:%M").to_string(), "00:05");
    }

    #[test]
    fn next_occurrence_is_strictly_after() {
        let after = ny(2026, 12, 10, 7, 0);
        let next = next_occurrence(&New_York, after, 7, 0, &[false; 7]).expect("next");
        assert!(next > after);
    }

    fn alarm_soon() -> (Alarm, DateTime<Local>) {
        let now = Local::now();
        let target = now + chrono::Duration::minutes(2);
        let alarm = Alarm::new(
            1,
            target.hour() as u8,
            target.minute() as u8,
            "test",
            [true; 7],
            None,
            5,
        );
        (alarm, now)
    }

    #[test]
    fn fires_once_and_not_twice_in_same_minute() {
        let (mut alarm, now) = alarm_soon();
        alarm.compute_next(now);
        let next = alarm.next_fire.expect("next fire");
        assert!(next > now);
        let fire_at = next + chrono::Duration::seconds(1);
        assert_eq!(alarm.check_due(fire_at, DEFAULT_GRACE), AlarmCheck::Fired);
        assert_eq!(alarm.check_due(fire_at, DEFAULT_GRACE), AlarmCheck::Waiting);
        assert!(alarm.next_fire.expect("rescheduled") > fire_at);
    }

    #[test]
    fn one_shot_disables_after_firing() {
        let now = Local::now();
        let target = now + chrono::Duration::minutes(2);
        let mut alarm = Alarm::new(
            2,
            target.hour() as u8,
            target.minute() as u8,
            "once",
            [false; 7],
            None,
            5,
        );
        alarm.compute_next(now);
        let next = alarm.next_fire.expect("next fire");
        assert_eq!(
            alarm.check_due(next + chrono::Duration::seconds(1), DEFAULT_GRACE),
            AlarmCheck::Fired
        );
        assert!(!alarm.enabled);
        assert_eq!(alarm.check_due(next, DEFAULT_GRACE), AlarmCheck::Disabled);
    }

    #[test]
    fn stale_alarm_is_skipped_not_fired() {
        let (mut alarm, now) = alarm_soon();
        alarm.compute_next(now);
        let next = alarm.next_fire.expect("next fire");
        assert_eq!(
            alarm.check_due(next + chrono::Duration::hours(2), DEFAULT_GRACE),
            AlarmCheck::Missed
        );
        assert!(alarm.next_fire.expect("rescheduled").timestamp() > (next.timestamp() + 3600));
    }

    #[test]
    fn missed_one_shot_is_disabled_not_rescheduled() {
        let now = Local::now();
        let target = now + chrono::Duration::minutes(2);
        let mut alarm = Alarm::new(
            3,
            target.hour() as u8,
            target.minute() as u8,
            "once",
            [false; 7],
            None,
            5,
        );
        alarm.compute_next(now);
        let next = alarm.next_fire.expect("next fire");
        assert_eq!(
            alarm.check_due(next + chrono::Duration::hours(2), DEFAULT_GRACE),
            AlarmCheck::Missed
        );
        assert!(!alarm.enabled);
        assert!(alarm.next_fire.is_none());
        assert_eq!(alarm.check_due(next, DEFAULT_GRACE), AlarmCheck::Disabled);
    }

    #[test]
    fn snooze_overdue_by_hours_is_missed_not_fired() {
        let (mut alarm, now) = alarm_soon();
        alarm.compute_next(now);
        alarm.snooze(now);
        let snooze_at = alarm.snoozed_until.expect("snoozed");
        assert_eq!(
            alarm.check_due(snooze_at + chrono::Duration::hours(3), DEFAULT_GRACE),
            AlarmCheck::Missed
        );
        assert!(alarm.snoozed_until.is_none());
        assert!(alarm.next_fire.expect("rescheduled") > snooze_at);
    }

    #[test]
    fn grace_boundary_is_inclusive() {
        let (mut alarm, now) = alarm_soon();
        alarm.compute_next(now);
        let next = alarm.next_fire.expect("next fire");
        assert_eq!(
            alarm.check_due(next + chrono::Duration::seconds(90), DEFAULT_GRACE),
            AlarmCheck::Fired
        );

        let (mut alarm, now) = alarm_soon();
        alarm.compute_next(now);
        let next = alarm.next_fire.expect("next fire");
        assert_eq!(
            alarm.check_due(next + chrono::Duration::seconds(91), DEFAULT_GRACE),
            AlarmCheck::Missed
        );
    }

    #[test]
    fn snooze_overdue_one_shot_is_disabled() {
        let now = Local::now();
        let target = now + chrono::Duration::minutes(2);
        let mut alarm = Alarm::new(
            4,
            target.hour() as u8,
            target.minute() as u8,
            "once",
            [false; 7],
            None,
            5,
        );
        alarm.compute_next(now);
        alarm.snooze(now);
        let snooze_at = alarm.snoozed_until.expect("snoozed");
        assert_eq!(
            alarm.check_due(snooze_at + chrono::Duration::minutes(30), DEFAULT_GRACE),
            AlarmCheck::Missed
        );
        assert!(!alarm.enabled);
        assert!(alarm.next_fire.is_none());
    }

    #[test]
    fn double_fire_guard_survives_rescheduling() {
        let (mut alarm, now) = alarm_soon();
        alarm.compute_next(now);
        let next = alarm.next_fire.expect("next fire");
        let fire_at = next + chrono::Duration::seconds(1);
        assert_eq!(alarm.check_due(fire_at, DEFAULT_GRACE), AlarmCheck::Fired);
        // Simulate a clock jump that moves next_fire back into the fired minute.
        alarm.next_fire = Some(next);
        assert_eq!(alarm.check_due(fire_at, DEFAULT_GRACE), AlarmCheck::Waiting);
    }

    #[test]
    fn snooze_fires_at_snooze_time() {
        let (mut alarm, now) = alarm_soon();
        alarm.compute_next(now);
        alarm.snooze(now);
        let snooze_at = alarm.snoozed_until.expect("snoozed");
        assert_eq!(
            alarm.check_due(snooze_at - chrono::Duration::seconds(30), DEFAULT_GRACE),
            AlarmCheck::Waiting
        );
        assert_eq!(
            alarm.check_due(snooze_at + chrono::Duration::seconds(1), DEFAULT_GRACE),
            AlarmCheck::Fired
        );
        assert!(alarm.snoozed_until.is_none());
    }

    #[test]
    fn disabled_alarms_do_not_fire() {
        let (mut alarm, now) = alarm_soon();
        alarm.set_enabled(false, now);
        assert!(alarm.next_fire.is_none());
        assert_eq!(alarm.check_due(now, DEFAULT_GRACE), AlarmCheck::Disabled);
    }

    #[test]
    fn clamping_protects_invalid_times() {
        let alarm = Alarm::new(9, 250, 250, "clamp", [false; 7], None, 0);
        assert_eq!(alarm.hour, 23);
        assert_eq!(alarm.minute, 59);
        assert_eq!(alarm.snooze_minutes, 1);
    }

    #[test]
    fn epoch_minute_is_stable_within_a_minute() {
        // 2026-01-01T00:00:30Z: comfortably inside a minute, independent of the
        // machine timezone.
        let now = DateTime::<Local>::from(
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_767_225_630),
        );
        let later = now + chrono::Duration::seconds(1);
        assert_eq!(epoch_minute(&now), epoch_minute(&later));
    }
}
