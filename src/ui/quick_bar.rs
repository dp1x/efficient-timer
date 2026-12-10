//! Hourglass-style quick command bar: `25m`, `14:30`, `dubai to tokyo`.

use chrono::{Offset, Utc};
use chrono_tz::Tz;
use egui::{RichText, TextEdit, Ui};

use crate::cities::CityEntry;
use crate::daemon::{AlarmSpec, DaemonCommand, DaemonHandle};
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

/// Draw the quick bar. Enter or [Run] executes the command.
pub fn show(ui: &mut Ui, state: &mut QuickBarState, daemon: &DaemonHandle, active_tab: &mut Tab) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Quick:").strong());
        let response = ui.add(
            TextEdit::singleline(&mut state.input)
                .hint_text("25m | 1h 30m 10s | 14:30 | dubai to tokyo")
                .desired_width(330.0)
                .font(egui::TextStyle::Monospace),
        );
        let run = widgets::button(ui, "Run");
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if run.clicked() || submitted {
            execute(state, daemon, active_tab);
            response.request_focus();
        }
    });
    match &state.feedback {
        Some(feedback) => {
            let color = if feedback.error {
                theme::ALERT_BG
            } else {
                theme::OK_GREEN
            };
            ui.label(
                RichText::new(feedback.text.as_str())
                    .size(11.0)
                    .color(color),
            );
        }
        None => {
            ui.label(
                RichText::new(
                    "Duration starts a timer, HH:MM sets an alarm, 'city to city' previews an offset.",
                )
                .size(11.0)
                .color(theme::SHADOW),
            );
        }
    }
}

fn execute(state: &mut QuickBarState, daemon: &DaemonHandle, active_tab: &mut Tab) {
    match parse_quick(&state.input) {
        Ok(QuickCommand::Timer { duration }) => {
            daemon.send(DaemonCommand::TimerAdd {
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
        }
        Ok(QuickCommand::Alarm { hour, minute }) => {
            daemon.send(DaemonCommand::AlarmAdd(AlarmSpec {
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
        }
        Ok(QuickCommand::ZonePair { from, to }) => match zone_preview(from, to) {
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

/// Live offset preview between two cities.
fn zone_preview(from: &CityEntry, to: &CityEntry) -> Option<String> {
    let from_tz: Tz = from.tz.parse().ok()?;
    let to_tz: Tz = to.tz.parse().ok()?;
    let now = Utc::now();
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

    #[test]
    fn dubai_to_tokyo_is_five_hours_ahead() {
        let from = lookup_city("dubai").expect("dubai");
        let to = lookup_city("tokyo").expect("tokyo");
        let text = zone_preview(from, to).expect("preview");
        assert!(text.contains("Dubai"));
        assert!(text.contains("Tokyo"));
        assert!(text.contains("+5h 00m"), "unexpected: {text}");
    }

    #[test]
    fn london_to_new_york_is_behind() {
        let from = lookup_city("london").expect("london");
        let to = lookup_city("nyc").expect("nyc");
        let text = zone_preview(from, to).expect("preview");
        assert!(
            text.contains("-5h 00m") || text.contains("-4h 00m"),
            "unexpected: {text}"
        );
    }
}
