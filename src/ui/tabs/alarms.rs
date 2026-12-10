//! Alarms tab: recurring alarms with repeat days, snooze and per-alarm sound.

use chrono::{DateTime, Local};
use egui::{RichText, TextEdit, Ui};

use crate::daemon::snapshot::Snapshot;
use crate::daemon::{AlarmSpec, DaemonCommand, DaemonHandle};

use crate::ui::widgets::IconKind;
use crate::ui::{theme, widgets};

const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const DAY_LETTERS: [char; 7] = ['M', 'T', 'W', 'T', 'F', 'S', 'S'];

/// Alarms tab UI state.
#[derive(Debug)]
pub struct AlarmsState {
    pub time_input: String,
    pub label: String,
    pub days: [bool; 7],
    pub snooze: u32,
    pub sound_input: String,
    pub error: Option<String>,
}

impl Default for AlarmsState {
    fn default() -> Self {
        Self {
            time_input: "07:00".to_string(),
            label: String::new(),
            days: [false; 7],
            snooze: 5,
            sound_input: String::new(),
            error: None,
        }
    }
}

/// Draw the alarms tab.
pub fn show(ui: &mut Ui, state: &mut AlarmsState, snapshot: &Snapshot, daemon: &DaemonHandle) {
    ui.horizontal(|ui| {
        ui.label("Time");
        ui.add(
            TextEdit::singleline(&mut state.time_input)
                .desired_width(54.0)
                .font(egui::TextStyle::Monospace),
        );
        ui.label("Label");
        ui.add(TextEdit::singleline(&mut state.label).desired_width(130.0));
        ui.label("Snooze");
        ui.add(
            egui::DragValue::new(&mut state.snooze)
                .range(1..=60)
                .suffix(" min"),
        );
        if widgets::button(ui, "Add Alarm").clicked() {
            add_alarm(state, daemon);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Repeat");
        for (index, name) in DAY_NAMES.iter().enumerate() {
            if ui.selectable_label(state.days[index], *name).clicked() {
                state.days[index] = !state.days[index];
            }
        }
        ui.label(
            RichText::new("(none selected = fire once)")
                .small()
                .color(theme::SHADOW),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Sound");
        ui.add(
            TextEdit::singleline(&mut state.sound_input)
                .desired_width(240.0)
                .hint_text("default chime, or path to .wav/.ogg/.mp3"),
        );
        if widgets::icon_button(ui, IconKind::Sound, true, "Preview sound").clicked() {
            let text = state.sound_input.trim();
            daemon.send(DaemonCommand::PreviewSound(if text.is_empty() {
                None
            } else {
                Some(std::path::PathBuf::from(text))
            }));
        }
    });
    if let Some(error) = &state.error {
        ui.label(RichText::new(error.as_str()).color(theme::ALERT_BG).small());
    }
    ui.add_space(4.0);

    widgets::table_frame(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::header_cell(ui, "On", 30.0);
            widgets::header_cell(ui, "Time", 56.0);
            widgets::header_cell(ui, "Label", 140.0);
            widgets::header_cell(ui, "Repeat", 90.0);
            widgets::header_cell(ui, "Snooze", 55.0);
            widgets::header_cell(ui, "Next", 115.0);
            widgets::header_cell(ui, "Sound", 140.0);
            widgets::header_cell(ui, "Controls", 30.0);
        });
        if snapshot.alarms.is_empty() {
            ui.add_space(3.0);
            ui.label(
                RichText::new("No alarms yet - add one above or type '07:00' in the Quick bar.")
                    .italics()
                    .color(theme::SHADOW),
            );
        }
        for alarm in &snapshot.alarms {
            let row = ui
                .horizontal(|ui| {
                    let mut enabled = alarm.enabled;
                    if ui.checkbox(&mut enabled, "").changed() {
                        daemon.send(DaemonCommand::AlarmSetEnabled(alarm.id, enabled));
                    }
                    widgets::cell(
                        ui,
                        &format!("{:02}:{:02}", alarm.hour, alarm.minute),
                        56.0,
                        true,
                        false,
                    );
                    widgets::cell(ui, &alarm.label, 140.0, false, false);
                    widgets::cell(ui, &repeat_label(&alarm.days), 90.0, false, false);
                    widgets::cell(
                        ui,
                        &format!("{} min", alarm.snooze_minutes),
                        55.0,
                        true,
                        false,
                    );
                    let next = match (alarm.snoozed_until, alarm.next_fire) {
                        (Some(snoozed), _) => format!("Snooze {}", snoozed.format("%H:%M")),
                        (None, Some(next)) => format!("{}", next.format("%a %H:%M")),
                        (None, None) => "-".to_string(),
                    };
                    widgets::cell(ui, &next, 115.0, true, false);
                    let sound = alarm
                        .sound
                        .as_ref()
                        .map(|path| {
                            path.file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.display().to_string())
                        })
                        .unwrap_or_else(|| "chime".to_string());
                    widgets::cell(ui, &sound, 140.0, false, false);
                    if widgets::icon_button(ui, IconKind::Delete, true, "Delete alarm").clicked() {
                        daemon.send(DaemonCommand::AlarmDelete(alarm.id));
                    }
                })
                .response;
            ui.painter().hline(
                row.rect.x_range(),
                row.rect.bottom() + 1.0,
                egui::Stroke::new(1.0, theme::ROW_TINT),
            );
        }
    });
}

fn repeat_label(days: &[bool; 7]) -> String {
    if days.iter().all(|day| *day) {
        return "Daily".to_string();
    }
    if days.iter().all(|day| !*day) {
        return "Once".to_string();
    }
    if days[..5].iter().all(|day| *day) && days[5..].iter().all(|day| !*day) {
        return "Weekdays".to_string();
    }
    days.iter()
        .enumerate()
        .map(|(index, on)| if *on { DAY_LETTERS[index] } else { '-' })
        .collect()
}

fn add_alarm(state: &mut AlarmsState, daemon: &DaemonHandle) {
    let Some((hour, minute)) = parse_time(&state.time_input) else {
        state.error = Some("Invalid time - use HH:MM between 00:00 and 23:59".to_string());
        return;
    };
    state.error = None;
    let sound = {
        let text = state.sound_input.trim();
        if text.is_empty() {
            None
        } else {
            Some(std::path::PathBuf::from(text))
        }
    };
    daemon.send(DaemonCommand::AlarmAdd(AlarmSpec {
        hour,
        minute,
        label: state.label.trim().to_string(),
        days: state.days,
        sound,
        snooze_minutes: state.snooze.clamp(1, 60),
        enabled: true,
    }));
    state.label.clear();
    state.days = [false; 7];
}

/// Parse `H:MM` / `HH:MM` into (hour, minute).
fn parse_time(text: &str) -> Option<(u8, u8)> {
    let (hour, minute) = text.trim().split_once(':')?;
    let hour: u32 = hour.trim().parse().ok()?;
    let minute: u32 = minute.trim().parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour as u8, minute as u8))
}

/// Countdown label for the next alarm, if any.
pub fn next_alarm_text(snapshot: &Snapshot, now: &DateTime<Local>) -> Option<String> {
    let next = snapshot
        .alarms
        .iter()
        .filter(|alarm| alarm.enabled)
        .filter_map(|alarm| alarm.snoozed_until.or(alarm.next_fire))
        .min()?;
    let delta = next
        .signed_duration_since(*now)
        .to_std()
        .unwrap_or_default();
    Some(format!(
        "Next alarm {} at {} ({})",
        next.format("%a"),
        next.format("%H:%M"),
        crate::format::format_duration(delta, false)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_times() {
        assert_eq!(parse_time("07:00"), Some((7, 0)));
        assert_eq!(parse_time(" 23:59 "), Some((23, 59)));
        assert_eq!(parse_time("0:05"), Some((0, 5)));
    }

    #[test]
    fn rejects_invalid_times() {
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("12:60"), None);
        assert_eq!(parse_time("noon"), None);
        assert_eq!(parse_time(""), None);
    }

    #[test]
    fn repeat_labels_are_human_readable() {
        assert_eq!(repeat_label(&[true; 7]), "Daily");
        assert_eq!(repeat_label(&[false; 7]), "Once");
        assert_eq!(
            repeat_label(&[true, true, true, true, true, false, false]),
            "Weekdays"
        );
        assert_eq!(
            repeat_label(&[true, false, false, false, false, false, true]),
            "M-----S"
        );
    }
}
