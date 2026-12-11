//! Pinned bottom status bar built from sunken bevel panes.

use chrono::{DateTime, Local};
use egui::{RichText, Ui};

use crate::clock::NtpState;
use crate::daemon::snapshot::Snapshot;
use crate::format;
use crate::mem::MemoryReport;

use super::{theme, widgets};

fn ntp_led(state: NtpState) -> egui::Color32 {
    match state {
        NtpState::Synced => theme::LED_GREEN,
        NtpState::Syncing | NtpState::Stale => theme::LED_AMBER,
        NtpState::Error => theme::LED_RED,
        NtpState::Off => theme::LED_OFF,
    }
}

fn ntp_short(snapshot: &Snapshot) -> String {
    match snapshot.clock.state {
        NtpState::Synced => format!(
            "NTP: Synced ({})",
            format::format_offset_ms(snapshot.clock.offset_ms)
        ),
        NtpState::Syncing => "NTP: Syncing".to_string(),
        NtpState::Stale => "NTP: Stale".to_string(),
        NtpState::Error => "NTP: Error".to_string(),
        NtpState::Off => "NTP: Off".to_string(),
    }
}

fn next_alarm(snapshot: &Snapshot) -> String {
    let next = snapshot
        .alarms
        .iter()
        .filter(|alarm| alarm.enabled)
        .filter_map(|alarm| alarm.snoozed_until.or(alarm.next_fire))
        .min();
    match next {
        Some(next) => format!("Next Alarm: {}", next.format("%H:%M")),
        None => "Next Alarm: None".to_string(),
    }
}

/// Draw the status bar (always pinned to the bottom edge by the caller).
pub fn show(
    ui: &mut Ui,
    snapshot: &Snapshot,
    memory: Option<MemoryReport>,
    _now: &DateTime<Local>,
) {
    let frame = egui::Frame::new()
        .fill(theme::FACE)
        .inner_margin(egui::Margin::symmetric(3, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                widgets::status_pane(ui, |ui| {
                    ui.horizontal(|ui| {
                        widgets::led(ui, theme::LED_GREEN);
                        ui.label(RichText::new("Daemon: Active").font(theme::ui_font(10.0)));
                    });
                });
                widgets::status_pane(ui, |ui| {
                    ui.horizontal(|ui| {
                        widgets::led(ui, ntp_led(snapshot.clock.state));
                        ui.label(RichText::new(ntp_short(snapshot)).font(theme::ui_font(10.0)));
                    });
                });
                widgets::status_pane(ui, |ui| {
                    ui.label(RichText::new(next_alarm(snapshot)).font(theme::ui_font(10.0)));
                });
                widgets::status_pane(ui, |ui| {
                    let active = snapshot.timers.iter().filter(|timer| timer.running).count();
                    ui.label(RichText::new(format!("Timers: {active}")).font(theme::ui_font(10.0)));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    widgets::status_pane(ui, |ui| {
                        let (text, tooltip) = match memory {
                            Some(report) => (
                                format!("RAM: {}", format::format_mb(report.private_bytes)),
                                Some(format!(
                                    "Private: {}\nWorking set: {}\n(Working set includes shared GPU/OpenGL DLLs.)",
                                    format::format_mb(report.private_bytes),
                                    format::format_mb(report.working_set_bytes)
                                )),
                            ),
                            None => ("RAM: n/a".to_string(), None),
                        };
                        let response =
                            ui.label(RichText::new(text).font(theme::ui_font(10.0)));
                        if let Some(tooltip) = tooltip {
                            let _ = response.on_hover_text(tooltip);
                        }
                    });
                });
            });
        });
    widgets::probe::record(widgets::Kind::StatusBar, frame.response.rect);
}
