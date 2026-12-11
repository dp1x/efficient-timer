//! Stopwatch tab: millisecond readout, control buttons and lap splits.

use std::time::Instant;

use egui::{RichText, Ui};

use crate::daemon::snapshot::Snapshot;
use crate::daemon::{DaemonCommand, DaemonHandle};
use crate::format;

use crate::ui::widgets::ColumnWidth;
use crate::ui::{theme, widgets};

/// Stopwatch tab UI state.
#[derive(Debug, Default)]
pub struct StopwatchState {
    pub export_feedback: Option<String>,
}

/// Draw the stopwatch tab.
pub fn show(
    ui: &mut Ui,
    state: &mut StopwatchState,
    snapshot: &Snapshot,
    daemon: &DaemonHandle,
    now: Instant,
) {
    let elapsed = snapshot.stopwatch.elapsed(now);
    widgets::group_box(ui, "Stopwatch", |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format::format_duration(elapsed, true))
                    .font(theme::mono_font(26.0))
                    .strong()
                    .color(theme::BLACK),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new("HH:MM:SS.mmm")
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
            });
        });
        ui.horizontal(|ui| {
            let running = snapshot.stopwatch.running();
            if widgets::button(ui, if running { "Pause" } else { "Start" }).clicked() {
                daemon.send(if running {
                    DaemonCommand::StopwatchPause
                } else {
                    DaemonCommand::StopwatchStart
                });
            }
            if widgets::button(ui, "Lap").clicked() {
                daemon.send(DaemonCommand::StopwatchLap);
            }
            if widgets::button(ui, "Reset").clicked() {
                daemon.send(DaemonCommand::StopwatchReset);
            }
            if widgets::button(ui, "Export CSV").clicked() {
                ui.ctx().copy_text(snapshot.stopwatch.to_csv());
                state.export_feedback = Some(format!(
                    "Copied {} laps to the clipboard",
                    snapshot.stopwatch.laps.len()
                ));
            }
            if let Some(feedback) = &state.export_feedback {
                ui.label(
                    RichText::new(feedback.as_str())
                        .size(10.0)
                        .color(theme::OK_GREEN),
                );
            }
        });
    });

    let title = format!("Lap Splits · {}", snapshot.stopwatch.laps.len());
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
                            ("#", ColumnWidth::Fixed(24.0)),
                            ("Split", ColumnWidth::Fixed(74.0)),
                            ("Total", ColumnWidth::Fixed(74.0)),
                            ("Delta vs Fastest", ColumnWidth::Stretch),
                        ],
                    );
                    widgets::list_header(ui, &columns);
                    egui::ScrollArea::vertical()
                        .scroll_bar_visibility(
                            egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if snapshot.stopwatch.laps.is_empty() {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("No laps - start the stopwatch and press Lap.")
                                        .italics()
                                        .size(11.0)
                                        .color(theme::TEXT_MUTED),
                                );
                            }
                            let fastest = snapshot.stopwatch.fastest_lap();
                            for (index, lap) in snapshot.stopwatch.laps.iter().enumerate() {
                                widgets::table_row(ui, index % 2 == 1, |ui| {
                                    widgets::cell(
                                        ui,
                                        &lap.index.to_string(),
                                        columns[0].1,
                                        true,
                                        false,
                                    );
                                    widgets::cell(
                                        ui,
                                        &format::format_duration(lap.split, true),
                                        columns[1].1,
                                        true,
                                        false,
                                    );
                                    widgets::cell(
                                        ui,
                                        &format::format_duration(lap.total, true),
                                        columns[2].1,
                                        true,
                                        false,
                                    );
                                    let (delta_text, delta_color) = match fastest {
                                        Some(fastest) if lap.split == fastest => {
                                            ("FASTEST".to_string(), theme::OK_GREEN)
                                        }
                                        Some(fastest) if lap.split > fastest => (
                                            format::format_signed_duration(
                                                lap.split - fastest,
                                                false,
                                            ),
                                            theme::LED_RED,
                                        ),
                                        Some(fastest) => (
                                            format::format_signed_duration(
                                                fastest - lap.split,
                                                true,
                                            ),
                                            theme::OK_GREEN,
                                        ),
                                        None => ("-".to_string(), theme::BLACK),
                                    };
                                    widgets::cell_colored(
                                        ui,
                                        &delta_text,
                                        columns[3].1,
                                        true,
                                        false,
                                        delta_color,
                                    );
                                });
                            }
                        });
                });
            });
        },
    );
}
