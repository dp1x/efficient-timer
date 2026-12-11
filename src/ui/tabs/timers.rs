//! Timers tab: create-timer controls and the active timer ListView.

use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use egui::{RichText, TextEdit, Ui};

use crate::config::Precision;
use crate::daemon::snapshot::Snapshot;
use crate::daemon::{DaemonCommand, DaemonHandle};
use crate::format;
use crate::parser::parse_duration;

use crate::ui::widgets::{ColumnWidth, IconKind};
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
}

impl Default for TimersState {
    fn default() -> Self {
        Self {
            name: String::new(),
            duration_input: "00:05:00".to_string(),
            looping: false,
            sound_input: String::new(),
            error: None,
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
    widgets::group_box(ui, "Create Timer", |ui| {
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.add(TextEdit::singleline(&mut state.name).desired_width(80.0));
            ui.label("Duration");
            ui.add(
                TextEdit::singleline(&mut state.duration_input)
                    .desired_width(62.0)
                    .font(egui::TextStyle::Monospace),
            );
            if widgets::button(ui, "Add & Start").clicked() {
                add_timer(state, daemon, true);
            }
            if widgets::button(ui, "Add").clicked() {
                add_timer(state, daemon, false);
            }
        });
        ui.horizontal(|ui| {
            for (label, secs) in PRESETS {
                if widgets::toggle_button(ui, label, false).clicked() {
                    state.duration_input = format::format_duration(Duration::from_secs(secs), false);
                }
            }
            ui.checkbox(&mut state.looping, "Loop");
        });
        ui.horizontal(|ui| {
            ui.label("Sound");
            ui.add(
                TextEdit::singleline(&mut state.sound_input)
                    .desired_width((ui.available_width() - 30.0).max(40.0))
                    .hint_text("default chime, or path to .wav/.ogg/.mp3"),
            );
            if widgets::icon_button(ui, IconKind::Sound, true, "Preview sound").clicked() {
                daemon.send(DaemonCommand::PreviewSound(sound_from(&state.sound_input)));
            }
        });
        if let Some(error) = &state.error {
            ui.label(RichText::new(error).color(theme::LED_RED).size(10.0));
        }
    });

    let title = format!("Active Timers · {}", snapshot.timers.len());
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
                            ("Name", ColumnWidth::Stretch),
                            ("Remaining", ColumnWidth::Fixed(76.0)),
                            ("End", ColumnWidth::Fixed(44.0)),
                            ("Finish", ColumnWidth::Fixed(26.0)),
                            ("Progress", ColumnWidth::Fixed(50.0)),
                            ("Controls", ColumnWidth::Fixed(72.0)),
                        ],
                    );
                    widgets::list_header(ui, &columns);
                    egui::ScrollArea::vertical()
                        .scroll_bar_visibility(
                            egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if snapshot.timers.is_empty() {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(
                                        "No timers - create one above or type 25m in Quick.",
                                    )
                                    .italics()
                                    .size(11.0)
                                    .color(theme::TEXT_MUTED),
                                );
                            }
                            for (index, timer) in snapshot.timers.iter().enumerate() {
                                widgets::table_row(ui, index % 2 == 1, |ui| {
                                    let name = if timer.name.trim().is_empty() {
                                        "(unnamed)".to_string()
                                    } else {
                                        timer.name.clone()
                                    };
                                    widgets::cell(ui, &name, columns[0].1, false, false);
                                    let remaining = timer.remaining(now);
                                    widgets::cell_colored(
                                        ui,
                                        &format::format_duration(
                                            remaining,
                                            precision.has_millis(),
                                        ),
                                        columns[1].1,
                                        true,
                                        false,
                                        if timer.finished {
                                            theme::LED_RED
                                        } else {
                                            theme::BLACK
                                        },
                                    );
                                    let end = if timer.running {
                                        let delta =
                                            chrono::Duration::from_std(remaining).unwrap_or_default();
                                        (*now_local + delta).format("%H:%M").to_string()
                                    } else {
                                        "--:--".to_string()
                                    };
                                    widgets::cell(ui, &end, columns[2].1, true, false);
                                    if widgets::toggle_button(
                                        ui,
                                        if timer.looping { "L" } else { "A" },
                                        timer.looping,
                                    )
                                    .on_hover_text("Finish action: Alert stops, Loop restarts")
                                    .clicked()
                                    {
                                        daemon.send(DaemonCommand::TimerToggleLoop(timer.id));
                                    }
                                    widgets::progress_bar(
                                        ui,
                                        timer.progress(now),
                                        columns[4].1 - 4.0,
                                    );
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
                                    if widgets::icon_button(ui, IconKind::Reset, true, "Reset")
                                        .clicked()
                                    {
                                        daemon.send(DaemonCommand::TimerReset(timer.id));
                                    }
                                    if widgets::icon_button(ui, IconKind::Delete, true, "Delete")
                                        .clicked()
                                    {
                                        daemon.send(DaemonCommand::TimerDelete(timer.id));
                                    }
                                });
                            }
                        });
                });
            });
        },
    );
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
        [hours, minutes, seconds] => Some(Duration::from_secs(hours * 3600 + minutes * 60 + seconds)),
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
