//! Formatting helpers for clocks, durations, offsets and byte sizes.

use std::time::Duration;

use chrono::{DateTime, Offset, TimeZone, Timelike};

use crate::config::Precision;

/// Format a wall-clock time according to the user's display precision.
pub fn format_clock<Tz: TimeZone>(time: &DateTime<Tz>, precision: Precision) -> String {
    match precision {
        Precision::HoursMinutes => format!("{:02}:{:02}", time.hour(), time.minute()),
        Precision::HoursMinutesSeconds => {
            format!(
                "{:02}:{:02}:{:02}",
                time.hour(),
                time.minute(),
                time.second()
            )
        }
        Precision::HoursMinutesSecondsMillis => format!(
            "{:02}:{:02}:{:02}.{:03}",
            time.hour(),
            time.minute(),
            time.second(),
            time.timestamp_subsec_millis()
        ),
    }
}

/// Format the calendar date of a timestamp, e.g. `Wed 2026-12-10`.
pub fn format_date<Tz: TimeZone>(time: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    time.format("%a %Y-%m-%d").to_string()
}

/// Format a UTC offset as `+HH:MM` / `-HH:MM`.
pub fn format_utc_offset<Tz: TimeZone>(time: &DateTime<Tz>) -> String {
    let seconds = time.offset().fix().local_minus_utc();
    format_offset_seconds(seconds)
}

/// Format an offset given in seconds as `+HH:MM`.
pub fn format_offset_seconds(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let abs = seconds.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    format!("{sign}{hours:02}:{minutes:02}")
}

/// Format a duration as `HH:MM:SS` or `HH:MM:SS.mmm`.
pub fn format_duration(duration: Duration, show_millis: bool) -> String {
    let total_ms = duration.as_millis();
    let millis = total_ms % 1000;
    let total_secs = total_ms / 1000;
    let secs = total_secs % 60;
    let mins = (total_secs / 60) % 60;
    let hours = total_secs / 3600;
    if show_millis {
        format!("{hours:02}:{mins:02}:{secs:02}.{millis:03}")
    } else {
        format!("{hours:02}:{mins:02}:{secs:02}")
    }
}

/// Format a signed lap delta as `+MM:SS.mmm` / `-MM:SS.mmm`.
pub fn format_signed_duration(delta: Duration, negative: bool) -> String {
    let sign = if negative { '-' } else { '+' };
    let total_ms = delta.as_millis();
    let millis = total_ms % 1000;
    let total_secs = total_ms / 1000;
    let secs = total_secs % 60;
    let mins = total_secs / 60;
    format!("{sign}{mins:02}:{secs:02}.{millis:03}")
}

/// Format a measured clock offset in milliseconds, e.g. `+12.3 ms`.
pub fn format_offset_ms(offset_ms: i64) -> String {
    let sign = if offset_ms < 0 { '-' } else { '+' };
    let abs = offset_ms.unsigned_abs();
    let whole = abs / 1000;
    let frac = abs % 1000;
    let prefix = if whole > 0 {
        format!("{sign}{whole}.{frac:03}")
    } else {
        format!("{sign}0.{frac:03}")
    };
    let trimmed = prefix.trim_end_matches('0');
    let trimmed = if trimmed.ends_with('.') {
        format!("{trimmed}0")
    } else {
        trimmed.to_string()
    };
    format!("{trimmed} ms")
}

/// Format a byte count as megabytes with one decimal, e.g. `24.3 MB`.
pub fn format_mb(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    format!("{mb:.1} MB")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    fn fixed_offset_time() -> DateTime<chrono::FixedOffset> {
        DateTime::parse_from_rfc3339("2026-12-10T14:05:09.123+02:00")
            .unwrap_or_else(|_| DateTime::UNIX_EPOCH.fixed_offset())
    }

    #[test]
    fn formats_clock_precisions() {
        let t = fixed_offset_time();
        assert_eq!(format_clock(&t, Precision::HoursMinutes), "14:05");
        assert_eq!(format_clock(&t, Precision::HoursMinutesSeconds), "14:05:09");
        assert_eq!(
            format_clock(&t, Precision::HoursMinutesSecondsMillis),
            "14:05:09.123"
        );
    }

    #[test]
    fn formats_duration_with_and_without_millis() {
        assert_eq!(
            format_duration(Duration::from_millis(3_725_004), false),
            "01:02:05"
        );
        assert_eq!(
            format_duration(Duration::from_millis(3_725_004), true),
            "01:02:05.004"
        );
        assert_eq!(format_duration(Duration::ZERO, true), "00:00:00.000");
    }

    #[test]
    fn formats_offsets() {
        assert_eq!(format_offset_seconds(0), "+00:00");
        assert_eq!(format_offset_seconds(14_400), "+04:00");
        assert_eq!(format_offset_seconds(-18_000), "-05:00");
        assert_eq!(format_offset_seconds(19_800), "+05:30");
        assert_eq!(format_offset_ms(0), "+0.0 ms");
        assert_eq!(format_offset_ms(42), "+42.0 ms");
        assert_eq!(format_offset_ms(-1234), "-1.234 ms");
        assert_eq!(format_offset_ms(1234), "+1.234 ms");
    }

    #[test]
    fn formats_megabytes() {
        assert_eq!(format_mb(0), "0.0 MB");
        assert_eq!(format_mb(1024 * 1024), "1.0 MB");
        assert_eq!(format_mb(25_400_000), "24.2 MB");
    }

    #[test]
    fn formats_signed_durations() {
        assert_eq!(
            format_signed_duration(Duration::from_millis(65_432), false),
            "+01:05.432"
        );
        assert_eq!(
            format_signed_duration(Duration::from_millis(65_432), true),
            "-01:05.432"
        );
    }

    #[test]
    fn formats_dates() {
        let t = fixed_offset_time();
        assert_eq!(format_date(&t), "Thu 2026-12-10");
    }
}
