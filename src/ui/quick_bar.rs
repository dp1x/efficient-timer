//! Quick command input: `25m`, `14:30`, `dubai to tokyo`.

use chrono::{Offset, Utc};
use chrono_tz::Tz;
use egui::{RichText, Ui};

use crate::cities::CityEntry;
use crate::daemon::{AlarmSpec, CommandSink, DaemonCommand};
use crate::format;
use crate::parser::{parse_quick, QuickCommand};

use super::tabs::Tab;
use super::theme;
use super::widgets;

/// One line of feedback under the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feedback {
    pub text: String,
    pub error: bool,
}

/// Quick bar UI state.
#[derive(Debug, Default)]
pub struct QuickBarState {
    pub input: String,
    pub feedback: Option<Feedback>,
}

/// Draw the quick command row plus feedback line.
pub fn show(
    ui: &mut Ui,
    state: &mut QuickBarState,
    sink: &dyn CommandSink,
    active_tab: &mut Tab,
    now: &chrono::DateTime<chrono::Local>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Quick:").font(theme::ui_font(12.0)));
        let input_width = (ui.available_width() - 48.0).max(60.0);
        let response = widgets::input(
            ui,
            &mut state.input,
            "25m | 14:30 | dubai to tokyo",
            true,
            input_width,
        );
        let run = widgets::button(ui, "Run");
        let submitted =
            response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if run.clicked() || submitted {
            execute(state, sink, active_tab, now);
            response.request_focus();
        }
    });
    match &state.feedback {
        Some(feedback) => {
            let color = if feedback.error {
                theme::LED_RED
            } else {
                theme::OK_GREEN
            };
            ui.label(RichText::new(&feedback.text).size(10.0).color(color));
        }
        None => {
            ui.label(
                RichText::new("Duration = timer, HH:MM = alarm, 'city to city' = offset preview")
                    .size(10.0)
                    .color(theme::TEXT_MUTED),
            );
        }
    }
}

fn execute(
    state: &mut QuickBarState,
    sink: &dyn CommandSink,
    active_tab: &mut Tab,
    now: &chrono::DateTime<chrono::Local>,
) {
    match parse_quick(&state.input) {
        Ok(QuickCommand::Timer { duration }) => {
            sink.send(DaemonCommand::TimerAdd {
                name: format!("Quick {}", format::format_duration(duration, false)),
                total: duration,
                looping: false,
                sound: None,
                start: true,
            });
            state.feedback = Some(Feedback {
                text: format!("Timer started: {}", format::format_duration(duration, true)),
                error: false,
            });
            state.input.clear();
            *active_tab = Tab::Timers;
        }
        Ok(QuickCommand::Alarm { hour, minute }) => {
            sink.send(DaemonCommand::AlarmAdd(AlarmSpec {
                hour,
                minute,
                label: "Quick alarm".to_string(),
                days: [false; 7],
                sound: None,
                snooze_minutes: 5,
                enabled: true,
            }));
            state.feedback = Some(Feedback {
                text: format!("One-shot alarm set for {hour:02}:{minute:02}"),
                error: false,
            });
            state.input.clear();
            *active_tab = Tab::Alarms;
        }
        Ok(QuickCommand::ZonePair { from, to }) => match zone_preview(from, to, now) {
            Some(text) => {
                state.feedback = Some(Feedback { text, error: false });
                *active_tab = Tab::World;
            }
            None => {
                state.feedback = Some(Feedback {
                    text: "Unknown timezone in the city table".to_string(),
                    error: true,
                });
            }
        },
        Err(err) => {
            state.feedback = Some(Feedback {
                text: err.to_string(),
                error: true,
            });
        }
    }
}

/// Live offset preview between two cities, using the corrected app clock.
fn zone_preview(
    from: &CityEntry,
    to: &CityEntry,
    now: &chrono::DateTime<chrono::Local>,
) -> Option<String> {
    let from_tz: Tz = from.tz.parse().ok()?;
    let to_tz: Tz = to.tz.parse().ok()?;
    let now = now.with_timezone(&Utc);
    let from_local = now.with_timezone(&from_tz);
    let to_local = now.with_timezone(&to_tz);
    let diff_secs =
        to_local.offset().fix().local_minus_utc() - from_local.offset().fix().local_minus_utc();
    let sign = if diff_secs < 0 { '-' } else { '+' };
    let abs = diff_secs.unsigned_abs();
    Some(format!(
        "{} {}  ->  {} {}   ({sign}{}h {:02}m)",
        from.name,
        from_local.format("%H:%M"),
        to.name,
        to_local.format("%H:%M"),
        abs / 3600,
        (abs % 3600) / 60
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cities::lookup_city;

    fn fixed_now() -> chrono::DateTime<chrono::Local> {
        // 2026-06-15 12:00:00 UTC, a date where neither hemisphere is mid-shift.
        chrono::DateTime::<chrono::Local>::from(
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_781_524_800),
        )
    }

    #[test]
    fn dubai_to_tokyo_is_five_hours_ahead() {
        let from = lookup_city("dubai").expect("dubai");
        let to = lookup_city("tokyo").expect("tokyo");
        let text = zone_preview(from, to, &fixed_now()).expect("preview");
        assert!(text.contains("Dubai"));
        assert!(text.contains("Tokyo"));
        assert!(text.contains("+5h 00m"), "unexpected: {text}");
    }

    #[test]
    fn london_to_new_york_is_behind() {
        let from = lookup_city("london").expect("london");
        let to = lookup_city("nyc").expect("nyc");
        let text = zone_preview(from, to, &fixed_now()).expect("preview");
        assert!(
            text.contains("-5h 00m") || text.contains("-4h 00m"),
            "unexpected: {text}"
        );
    }

    #[test]
    fn preview_follows_the_corrected_clock() {
        // The preview reads the passed (corrected) instant, never the OS clock.
        let from = lookup_city("london").expect("london");
        let to = lookup_city("tokyo").expect("tokyo");
        let now = fixed_now();
        let a = zone_preview(from, to, &now).expect("preview");
        let b = zone_preview(from, to, &(now + chrono::Duration::hours(1))).expect("preview");
        assert_ne!(a, b, "an hour later must change the shown times");
    }
}
