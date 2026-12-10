//! Timers tab: dense multi-timer grid with per-timer sound and loop control.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use egui::{RichText, TextEdit, Ui};

use crate::config::Precision;
use crate::daemon::snapshot::Snapshot;
use crate::daemon::{DaemonCommand, DaemonHandle};
use crate::format;
use crate::parser::parse_duration;

use crate::ui::widgets::IconKind;
use crate::ui::{theme, widgets};

/// Preset durations offered as one-click chips.
const PRESETS: [(&str, u64); 6] = [
    ("5m", 300),
    ("10m", 600),
    ("15m", 900),
    ("25m", 1500),
    ("45m", 2700),
    ("1h", 3600),
];

/// Timers tab UI state.
#[derive(Debug)]
pub struct TimersState {
    pub name: String,
    pub duration_input: String,
    pub looping: bool,
    pub sound_input: String,
    pub error: Option<String>,
    /// Per-timer sound path edit buffers.
    pub sound_edits: HashMap<u64, String>,
}

impl Default for TimersState {
    fn default() -> Self {
        Self {
            name: String::new(),
            duration_input: "00:05:00".to_string(),
            looping: false,
            sound_input: String::new(),
            error: None,
            sound_edits: HashMap::new(),
        }
    }
}

/// Draw the timers tab.
pub fn show(
    ui: &mut Ui,
    state: &mut TimersState,
    snapshot: &Snapshot,
    daemon: &DaemonHandle,
    now: Instant,
    now_local: &DateTime<Local>,
    precision: Precision,
) {
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut state.name).desired_width(110.0));
        ui.label("Duration");
        ui.add(
            TextEdit::singleline(&mut state.duration_input)
                .desired_width(90.0)
                .font(egui::TextStyle::Monospace),
        );
        ui.checkbox(&mut state.looping, "Loop");
        if widgets::button(ui, "Add & Start").clicked() {
            add_timer(state, daemon, true);
        }
        if widgets::button(ui, "Add").clicked() {
            add_timer(state, daemon, false);
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Presets:").small());
        for (label, secs) in PRESETS {
            if widgets::button(ui, label).clicked() {
                state.duration_input = format::format_duration(Duration::from_secs(secs), false);
            }
        }
        ui.label(RichText::new("Sound").small());
        ui.add(
            TextEdit::singleline(&mut state.sound_input)
                .desired_width(160.0)
                .hint_text("default chime"),
        );
        if widgets::icon_button(ui, IconKind::Sound, true, "Preview sound").clicked() {
            daemon.send(DaemonCommand::PreviewSound(sound_from(&state.sound_input)));
        }
    });
    if let Some(error) = &state.error {
        ui.label(RichText::new(error).color(theme::ALERT_BG).small());
    }
    ui.add_space(4.0);

    state
        .sound_edits
        .retain(|id, _| snapshot.timers.iter().any(|timer| timer.id == *id));

    widgets::table_frame(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::header_cell(ui, "Name", 130.0);
            widgets::header_cell(ui, "Remaining", 100.0);
            widgets::header_cell(ui, "Total", 75.0);
            widgets::header_cell(ui, "End Time", 80.0);
            widgets::header_cell(ui, "Finish", 50.0);
            widgets::header_cell(ui, "Progress", 90.0);
            widgets::header_cell(ui, "Sound", 118.0);
            widgets::header_cell(ui, "Controls", 80.0);
        });
        if snapshot.timers.is_empty() {
            ui.add_space(3.0);
            ui.label(
                RichText::new("No timers yet - add one above or type '25m' in the Quick bar.")
                    .italics()
                    .color(theme::SHADOW),
            );
        }
        for timer in &snapshot.timers {
            let row = ui
                .horizontal(|ui| {
                    let name = if timer.name.trim().is_empty() {
                        "(unnamed)".to_string()
                    } else {
                        timer.name.clone()
                    };
                    widgets::cell(ui, &name, 130.0, false, false);

                    let remaining = timer.remaining(now);
                    let remaining_color = if timer.finished {
                        theme::ALERT_BG
                    } else {
                        theme::TEXT
                    };
                    widgets::cell_colored(
                        ui,
                        &format::format_duration(remaining, precision.has_millis()),
                        100.0,
                        true,
                        false,
                        remaining_color,
                    );
                    widgets::cell(
                        ui,
                        &format::format_duration(Duration::from_millis(timer.total_ms), false),
                        75.0,
                        true,
                        false,
                    );
                    let end = if timer.running {
                        let delta = chrono::Duration::from_std(remaining).unwrap_or_default();
                        format::format_clock(
                            &(*now_local + delta),
                            Precision::HoursMinutesSeconds,
                        )
                    } else {
                        "--:--:--".to_string()
                    };
                    widgets::cell(ui, &end, 80.0, true, false);

                    if widgets::button(ui, if timer.looping { "Loop" } else { "Alert" }).clicked()
                    {
                        daemon.send(DaemonCommand::TimerToggleLoop(timer.id));
                    }
                    widgets::progress_bar(ui, timer.progress(now), 90.0);

                    let buffer = state
                        .sound_edits
                        .entry(timer.id)
                        .or_insert_with(|| {
                            timer
                                .sound
                                .as_ref()
                                .map(|path| path.display().to_string())
                                .unwrap_or_default()
                        });
                    let response = ui.add(
                        TextEdit::singleline(buffer)
                            .desired_width(118.0)
                            .hint_text("default"),
                    );
                    if response.lost_focus() {
                        let text = buffer.trim().to_string();
                        let sound = if text.is_empty() {
                            None
                        } else {
                            Some(std::path::PathBuf::from(text))
                        };
                        daemon.send(DaemonCommand::TimerSetSound(timer.id, sound));
                    }

                    if widgets::icon_button(
                        ui,
                        if timer.running {
                            IconKind::Pause
                        } else {
                            IconKind::Play
                        },
                        !timer.finished,
                        if timer.running { "Pause" } else { "Start" },
                    )
                    .clicked()
                    {
                        daemon.send(if timer.running {
                            DaemonCommand::TimerPause(timer.id)
                        } else {
                            DaemonCommand::TimerStart(timer.id)
                        });
                    }
                    if widgets::icon_button(ui, IconKind::Reset, true, "Reset").clicked() {
                        daemon.send(DaemonCommand::TimerReset(timer.id));
                    }
                    if widgets::icon_button(ui, IconKind::Delete, true, "Delete").clicked() {
                        daemon.send(DaemonCommand::TimerDelete(timer.id));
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

fn sound_from(input: &str) -> Option<std::path::PathBuf> {
    let text = input.trim();
    if text.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(text))
    }
}

fn add_timer(state: &mut TimersState, daemon: &DaemonHandle, start: bool) {
    let Some(duration) = parse_hms(&state.duration_input) else {
        state.error =
            Some("Invalid duration - use HH:MM:SS, MM:SS or forms like 25m / 1h 30m".to_string());
        return;
    };
    state.error = None;
    daemon.send(DaemonCommand::TimerAdd {
        name: state.name.trim().to_string(),
        total: duration,
        looping: state.looping,
        sound: sound_from(&state.sound_input),
        start,
    });
    state.name.clear();
}

/// Parse either `HH:MM:SS` / `MM:SS` or a human duration like `25m`.
fn parse_hms(text: &str) -> Option<Duration> {
    if let Some(duration) = parse_duration(text) {
        return Some(duration);
    }
    let parts: Vec<u64> = text
        .trim()
        .split(':')
        .map(|part| part.trim().parse::<u64>())
        .collect::<Result<_, _>>()
        .ok()?;
    match parts.as_slice() {
        [minutes, seconds] => Some(Duration::from_secs(minutes * 60 + seconds)),
        [hours, minutes, seconds] => {
            Some(Duration::from_secs(hours * 3600 + minutes * 60 + seconds))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hms_and_human_durations() {
        assert_eq!(parse_hms("00:05:00"), Some(Duration::from_secs(300)));
        assert_eq!(parse_hms("01:30:10"), Some(Duration::from_secs(5410)));
        assert_eq!(parse_hms("05:30"), Some(Duration::from_secs(330)));
        assert_eq!(parse_hms("25m"), Some(Duration::from_secs(1500)));
        assert_eq!(parse_hms("banana"), None);
        assert_eq!(parse_hms("1:2:3:4"), None);
    }

    #[test]
    fn sound_from_trims_and_maps_empty() {
        assert_eq!(sound_from(""), None);
        assert_eq!(sound_from("   "), None);
        assert_eq!(
            sound_from(" C:/sounds/bell.wav "),
            Some(std::path::PathBuf::from("C:/sounds/bell.wav"))
        );
    }
}
