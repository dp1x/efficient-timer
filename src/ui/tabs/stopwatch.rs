//! Stopwatch tab: millisecond precision, lap splits and CSV export.

use std::time::Instant;

use egui::{RichText, Ui};

use crate::daemon::snapshot::Snapshot;
use crate::daemon::{DaemonCommand, DaemonHandle};
use crate::format;

use crate::ui::widgets::IconKind;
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
    widgets::table_frame(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format::format_duration(elapsed, true))
                    .monospace()
                    .size(34.0)
                    .strong()
                    .color(theme::NAVY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("HH:MM:SS.mmm").small().color(theme::SHADOW));
            });
        });
    });
    ui.horizontal(|ui| {
        let running = snapshot.stopwatch.running();
        if widgets::icon_button(
            ui,
            if running {
                IconKind::Pause
            } else {
                IconKind::Play
            },
            true,
            if running { "Pause" } else { "Start" },
        )
        .clicked()
        {
            daemon.send(if running {
                DaemonCommand::StopwatchPause
            } else {
                DaemonCommand::StopwatchStart
            });
        }
        if widgets::icon_button(ui, IconKind::Plus, true, "Lap").clicked() {
            daemon.send(DaemonCommand::StopwatchLap);
        }
        if widgets::icon_button(ui, IconKind::Reset, true, "Reset").clicked() {
            daemon.send(DaemonCommand::StopwatchReset);
        }
        if widgets::button(ui, "Export CSV").clicked() {
            ui.ctx().copy_text(snapshot.stopwatch.to_csv());
            state.export_feedback = Some(format!(
                "Copied {} laps to the clipboard as CSV",
                snapshot.stopwatch.laps.len()
            ));
        }
        if let Some(feedback) = &state.export_feedback {
            ui.label(
                RichText::new(feedback.as_str())
                    .small()
                    .color(theme::OK_GREEN),
            );
        }
    });
    ui.add_space(4.0);

    widgets::table_frame(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::header_cell(ui, "Lap #", 45.0);
            widgets::header_cell(ui, "Split Time", 95.0);
            widgets::header_cell(ui, "Total Time", 95.0);
            widgets::header_cell(ui, "Delta vs Fastest", 110.0);
        });
        if snapshot.stopwatch.laps.is_empty() {
            ui.add_space(3.0);
            ui.label(
                RichText::new("No laps recorded - start the stopwatch and press Lap.")
                    .italics()
                    .color(theme::SHADOW),
            );
        }
        let fastest = snapshot.stopwatch.fastest_lap();
        for lap in &snapshot.stopwatch.laps {
            let (delta_text, delta_color) = match fastest {
                Some(fastest) if lap.split == fastest => ("FASTEST".to_string(), theme::OK_GREEN),
                Some(fastest) if lap.split > fastest => (
                    format::format_signed_duration(lap.split - fastest, false),
                    theme::ALERT_BG,
                ),
                Some(fastest) => (
                    format::format_signed_duration(fastest - lap.split, true),
                    theme::OK_GREEN,
                ),
                None => ("-".to_string(), theme::TEXT),
            };
            ui.horizontal(|ui| {
                widgets::cell(ui, &lap.index.to_string(), 45.0, true, false);
                widgets::cell(
                    ui,
                    &format::format_duration(lap.split, true),
                    95.0,
                    true,
                    false,
                );
                widgets::cell(
                    ui,
                    &format::format_duration(lap.total, true),
                    95.0,
                    true,
                    false,
                );
                widgets::cell_colored(ui, &delta_text, 110.0, true, false, delta_color);
            });
        }
    });
}
