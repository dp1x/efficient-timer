//! Alarms tab: create controls and the alarm ListView.

use chrono::{DateTime, Local};
use egui::{RichText, TextEdit, Ui};

use crate::daemon::snapshot::Snapshot;
use crate::daemon::{AlarmSpec, DaemonCommand, DaemonHandle};

use crate::ui::widgets::{ColumnWidth, IconKind};
use crate::ui::{theme, widgets};

const DAY_NAMES: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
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
    widgets::group_box(ui, "Create Alarm", |ui| {
        ui.horizontal(|ui| {
            ui.label("Time");
            ui.add(
                TextEdit::singleline(&mut state.time_input)
                    .desired_width(46.0)
                    .font(egui::TextStyle::Monospace),
            );
            ui.label("Label");
            ui.add(
                TextEdit::singleline(&mut state.label)
                    .desired_width((ui.available_width() - 160.0).max(40.0)),
            );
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
                if widgets::toggle_button(ui, name, state.days[index]).clicked() {
                    state.days[index] = !state.days[index];
                }
            }
            ui.label(
                RichText::new("(none = fire once)")
                    .size(10.0)
                    .color(theme::TEXT_MUTED),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Sound");
            ui.add(
                TextEdit::singleline(&mut state.sound_input)
                    .desired_width((ui.available_width() - 30.0).max(40.0))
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
            ui.label(RichText::new(error).color(theme::LED_RED).size(10.0));
        }
    });

    let title = format!("Alarms · {}", snapshot.alarms.len());
    let remaining = ui.available_size();
    ui.allocate_ui_with_layout(
        remaining,
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            widgets::group_box(ui, &title, |ui| {
                widgets::table_well(ui, |ui| {
                    let columns = widgets::resolve_columns(
                        ui.available_width() - widgets::SCROLLBAR_RESERVE,
                        &[
                            ("On", ColumnWidth::Fixed(22.0)),
                            ("Time", ColumnWidth::Fixed(40.0)),
                            ("Label", ColumnWidth::Stretch),
                            ("Repeat", ColumnWidth::Fixed(56.0)),
                            ("Next", ColumnWidth::Fixed(66.0)),
                            ("", ColumnWidth::Fixed(22.0)),
                        ],
                    );
                    widgets::list_header(ui, &columns);
                    egui::ScrollArea::vertical()
                        .scroll_bar_visibility(
                            egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if snapshot.alarms.is_empty() {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(
                                        "No alarms - add one above or type 07:00 in Quick.",
                                    )
                                    .italics()
                                    .size(11.0)
                                    .color(theme::TEXT_MUTED),
                                );
                            }
                            for (index, alarm) in snapshot.alarms.iter().enumerate() {
                                widgets::table_row(ui, index % 2 == 1, |ui| {
                                    let mut enabled = alarm.enabled;
                                    if widgets::checkbox(ui, &mut enabled, "").clicked() {
                                        daemon.send(DaemonCommand::AlarmSetEnabled(
                                            alarm.id,
                                            enabled,
                                        ));
                                    }
                                    widgets::cell(
                                        ui,
                                        &format!("{:02}:{:02}", alarm.hour, alarm.minute),
                                        columns[1].1,
                                        true,
                                        false,
                                    );
                                    widgets::cell(ui, &alarm.label, columns[2].1, false, false);
                                    widgets::cell(
                                        ui,
                                        &repeat_label(&alarm.days),
                                        columns[3].1,
                                        false,
                                        false,
                                    );
                                    let next = match (alarm.snoozed_until, alarm.next_fire) {
                                        (Some(snoozed), _) => {
                                            format!("Snooze {}", snoozed.format("%H:%M"))
                                        }
                                        (None, Some(next)) => next.format("%a %H:%M").to_string(),
                                        (None, None) => "-".to_string(),
                                    };
                                    widgets::cell(ui, &next, columns[4].1, true, false);
                                    if widgets::icon_button(ui, IconKind::Delete, true, "Delete")
                                        .clicked()
                                    {
                                        daemon.send(DaemonCommand::AlarmDelete(alarm.id));
                                    }
                                });
                            }
                        });
                });
            });
        },
    );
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
