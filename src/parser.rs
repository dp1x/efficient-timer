//! Quick-command bar parser.
//!
//! Accepted forms:
//! - `25m`, `1h 30m 10s`, `1h30m`, `1.5h`, `90` (bare number = minutes)
//! - `14:30`, `at 07:00` (alarm time)
//! - `dubai to tokyo`, `nyc to london` (city/timezone pair)

use std::time::Duration;

use crate::cities::{lookup_city, CityEntry};

/// Longest accepted duration: 999 hours.
pub const MAX_DURATION: Duration = Duration::from_secs(999 * 3600);

/// A successfully parsed quick command.
#[derive(Debug, Clone, PartialEq)]
pub enum QuickCommand {
    /// Start a countdown.
    Timer { duration: Duration },
    /// Create a daily alarm.
    Alarm { hour: u8, minute: u8 },
    /// Preview the offset between two cities.
    ZonePair {
        from: &'static CityEntry,
        to: &'static CityEntry,
    },
}

/// Why a quick command could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("Type a duration (25m), a time (14:30) or a city pair (dubai to tokyo)")]
    Empty,
    #[error("Unknown city '{0}'")]
    UnknownCity(String),
    #[error("Invalid time: use HH:MM between 00:00 and 23:59")]
    InvalidTime,
    #[error("Could not parse '{0}' as a duration, time or city pair")]
    Unknown(String),
}

/// Parse a quick command.
pub fn parse_quick(input: &str) -> Result<QuickCommand, ParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ParseError::Empty);
    }

    // City pair: "dubai to tokyo" / "nyc to london".
    let lower = trimmed.to_lowercase();
    if let Some((from, to)) = lower.split_once(" to ") {
        let from = from.trim();
        let to = to.trim();
        let from_city =
            lookup_city(from).ok_or_else(|| ParseError::UnknownCity(from.to_string()))?;
        let to_city = lookup_city(to).ok_or_else(|| ParseError::UnknownCity(to.to_string()))?;
        return Ok(QuickCommand::ZonePair {
            from: from_city,
            to: to_city,
        });
    }

    // Alarm time: "14:30" or "at 14:30".
    let time_candidate = lower.strip_prefix("at ").map(str::trim).unwrap_or(&lower);
    if time_candidate.contains(':') {
        if let Some((h, m)) = time_candidate.split_once(':') {
            if !h.is_empty()
                && !m.is_empty()
                && h.chars().all(|c| c.is_ascii_digit())
                && m.chars().all(|c| c.is_ascii_digit())
            {
                let hour: u32 = h.parse().map_err(|_| ParseError::InvalidTime)?;
                let minute: u32 = m.parse().map_err(|_| ParseError::InvalidTime)?;
                if hour > 23 || minute > 59 || h.len() > 2 || m.len() > 2 {
                    return Err(ParseError::InvalidTime);
                }
                return Ok(QuickCommand::Alarm {
                    hour: hour as u8,
                    minute: minute as u8,
                });
            }
        }
        return Err(ParseError::InvalidTime);
    }

    // Duration.
    if let Some(duration) = parse_duration(&lower) {
        return Ok(QuickCommand::Timer { duration });
    }

    Err(ParseError::Unknown(trimmed.to_string()))
}

/// Parse a human duration such as `1h 30m 10s`, `25m`, `1.5h`, `90`, `500ms`.
pub fn parse_duration(input: &str) -> Option<Duration> {
    let mut total_secs = 0.0_f64;
    let mut seen_any = false;
    let mut number = String::new();
    let mut chars = input.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() || c == '.' {
            number.push(c);
            chars.next();
        } else if c.is_whitespace() {
            chars.next();
        } else if c.is_ascii_alphabetic() {
            let mut unit = String::new();
            while let Some(&u) = chars.peek() {
                if u.is_ascii_alphabetic() {
                    unit.push(u);
                    chars.next();
                } else {
                    break;
                }
            }
            let value: f64 = number.parse().ok()?;
            let multiplier = match unit.as_str() {
                "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
                "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
                "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
                "ms" | "milli" | "millis" | "millisecond" | "milliseconds" => 0.001,
                _ => return None,
            };
            total_secs += value * multiplier;
            number.clear();
            seen_any = true;
        } else {
            return None;
        }
    }
    if !number.is_empty() {
        // A trailing bare number counts as minutes.
        let value: f64 = number.parse().ok()?;
        total_secs += value * 60.0;
        seen_any = true;
    }
    if !seen_any || !total_secs.is_finite() || total_secs <= 0.0 {
        return None;
    }
    let duration = Duration::try_from_secs_f64(total_secs).ok()?;
    if duration > MAX_DURATION {
        return None;
    }
    Some(duration)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timer(secs: u64) -> QuickCommand {
        QuickCommand::Timer {
            duration: Duration::from_secs(secs),
        }
    }

    #[test]
    fn parses_simple_durations() {
        assert_eq!(parse_quick("25m"), Ok(timer(25 * 60)));
        assert_eq!(parse_quick("90s"), Ok(timer(90)));
        assert_eq!(parse_quick("2h"), Ok(timer(7200)));
        assert_eq!(parse_quick("90"), Ok(timer(90 * 60)));
        assert_eq!(parse_quick("45"), Ok(timer(45 * 60)));
    }

    #[test]
    fn parses_compound_durations() {
        assert_eq!(parse_quick("1h 30m 10s"), Ok(timer(5410)));
        assert_eq!(parse_quick("1h30m"), Ok(timer(5400)));
        assert_eq!(parse_quick("1.5h"), Ok(timer(5400)));
        assert_eq!(parse_quick("1h 30"), Ok(timer(5400)));
        assert_eq!(
            parse_quick("500ms"),
            Ok(QuickCommand::Timer {
                duration: Duration::from_millis(500),
            })
        );
    }

    #[test]
    fn rejects_bad_durations() {
        assert!(parse_duration("0m").is_none());
        assert!(parse_duration("-5m").is_none());
        assert!(parse_duration("10x").is_none());
        assert!(parse_duration("m").is_none());
        assert!(parse_duration("1h banana").is_none());
        assert!(parse_duration("1000h").is_none());
    }

    #[test]
    fn parses_alarm_times() {
        assert_eq!(
            parse_quick("14:30"),
            Ok(QuickCommand::Alarm {
                hour: 14,
                minute: 30
            })
        );
        assert_eq!(
            parse_quick("07:00"),
            Ok(QuickCommand::Alarm { hour: 7, minute: 0 })
        );
        assert_eq!(
            parse_quick("at 7:05"),
            Ok(QuickCommand::Alarm { hour: 7, minute: 5 })
        );
    }

    #[test]
    fn rejects_bad_times() {
        assert_eq!(parse_quick("25:00"), Err(ParseError::InvalidTime));
        assert_eq!(parse_quick("12:75"), Err(ParseError::InvalidTime));
        assert_eq!(parse_quick("ab:cd"), Err(ParseError::InvalidTime));
        assert_eq!(parse_quick("100:00"), Err(ParseError::InvalidTime));
    }

    #[test]
    fn parses_city_pairs() {
        let Ok(QuickCommand::ZonePair { from, to }) = parse_quick("dubai to tokyo") else {
            panic!("expected zone pair");
        };
        assert_eq!(from.name, "Dubai");
        assert_eq!(to.name, "Tokyo");
        let Ok(QuickCommand::ZonePair { from, to }) = parse_quick("NYC to London") else {
            panic!("expected zone pair");
        };
        assert_eq!(from.name, "New York");
        assert_eq!(to.name, "London");
    }

    #[test]
    fn rejects_unknown_city_pairs() {
        assert_eq!(
            parse_quick("dubai to atlantis"),
            Err(ParseError::UnknownCity("atlantis".to_string()))
        );
        assert_eq!(
            parse_quick("gotham to tokyo"),
            Err(ParseError::UnknownCity("gotham".to_string()))
        );
    }

    #[test]
    fn empty_and_unknown_inputs() {
        assert_eq!(parse_quick(""), Err(ParseError::Empty));
        assert_eq!(parse_quick("   "), Err(ParseError::Empty));
        assert_eq!(
            parse_quick("hello world"),
            Err(ParseError::Unknown("hello world".to_string()))
        );
    }

    #[test]
    fn max_duration_boundary() {
        assert!(parse_duration("999h").is_some());
        assert!(parse_duration("999h 1m").is_none());
    }

    #[test]
    fn quick_command_table() {
        enum Expected {
            Timer(Duration),
            Alarm(u8, u8),
            Zone(&'static str, &'static str),
            Err(ParseError),
        }

        let cases: &[(&str, Expected)] = &[
            ("25m", Expected::Timer(Duration::from_secs(25 * 60))),
            ("1h 30m 10s", Expected::Timer(Duration::from_secs(5410))),
            ("1h30m", Expected::Timer(Duration::from_secs(5400))),
            ("1.5h", Expected::Timer(Duration::from_secs(5400))),
            ("90", Expected::Timer(Duration::from_secs(90 * 60))),
            ("500ms", Expected::Timer(Duration::from_millis(500))),
            ("25 m", Expected::Timer(Duration::from_secs(25 * 60))),
            ("14:30", Expected::Alarm(14, 30)),
            ("at 7:05", Expected::Alarm(7, 5)),
            ("00:00", Expected::Alarm(0, 0)),
            ("23:59", Expected::Alarm(23, 59)),
            ("24:00", Expected::Err(ParseError::InvalidTime)),
            ("1:2:3", Expected::Err(ParseError::InvalidTime)),
            ("dubai to tokyo", Expected::Zone("Dubai", "Tokyo")),
            ("NYC to London", Expected::Zone("New York", "London")),
            (
                "dubai to atlantis",
                Expected::Err(ParseError::UnknownCity("atlantis".into())),
            ),
            ("", Expected::Err(ParseError::Empty)),
            ("   ", Expected::Err(ParseError::Empty)),
            (
                "banana",
                Expected::Err(ParseError::Unknown("banana".into())),
            ),
            (
                "1h banana",
                Expected::Err(ParseError::Unknown("1h banana".into())),
            ),
            (
                "999h 1m",
                Expected::Err(ParseError::Unknown("999h 1m".into())),
            ),
            ("1000h", Expected::Err(ParseError::Unknown("1000h".into()))),
            ("0m", Expected::Err(ParseError::Unknown("0m".into()))),
            ("-5m", Expected::Err(ParseError::Unknown("-5m".into()))),
            (
                "1.5.5h",
                Expected::Err(ParseError::Unknown("1.5.5h".into())),
            ),
            ("1e9h", Expected::Err(ParseError::Unknown("1e9h".into()))),
        ];

        for (input, expected) in cases {
            let actual = parse_quick(input);
            match expected {
                Expected::Timer(duration) => assert_eq!(
                    actual,
                    Ok(QuickCommand::Timer {
                        duration: *duration,
                    }),
                    "input {input:?}"
                ),
                Expected::Alarm(hour, minute) => assert_eq!(
                    actual,
                    Ok(QuickCommand::Alarm {
                        hour: *hour,
                        minute: *minute,
                    }),
                    "input {input:?}"
                ),
                Expected::Zone(from, to) => match actual {
                    Ok(QuickCommand::ZonePair { from: f, to: t }) => {
                        assert_eq!((f.name, t.name), (*from, *to), "input {input:?}");
                    }
                    other => panic!("{input:?}: expected zone pair, got {other:?}"),
                },
                Expected::Err(error) => {
                    assert_eq!(actual, Err(error.clone()), "input {input:?}");
                }
            }
        }
    }
}
