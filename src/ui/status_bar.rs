//! qBittorrent-style one-line status bar.

use chrono::{DateTime, Local};
use egui::{RichText, Ui};

use crate::clock::NtpState;
use crate::daemon::snapshot::Snapshot;
use crate::format;

use super::{theme, widgets};

/// Draw the bottom status strip.
pub fn show(ui: &mut Ui, snapshot: &Snapshot, ram_bytes: Option<u64>, now: &DateTime<Local>) {
    egui::Frame::new()
        .fill(theme::WINDOW_BG)
        .inner_margin(egui::Margin::symmetric(4, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Daemon: Active").small());
                widgets::status_separator(ui);

                let ntp = match snapshot.clock.state {
                    NtpState::Synced => format!(
                        "NTP: Synced ({}, RTT {} ms)",
                        format::format_offset_ms(snapshot.clock.offset_ms),
                        snapshot.clock.rtt_ms
                    ),
                    NtpState::Syncing => "NTP: Syncing".to_string(),
                    NtpState::Stale => "NTP: Stale".to_string(),
                    NtpState::Error => "NTP: Error".to_string(),
                    NtpState::Off => "NTP: Off".to_string(),
                };
                ui.label(RichText::new(ntp).small());
                widgets::status_separator(ui);

                let next = snapshot
                    .alarms
                    .iter()
                    .filter(|alarm| alarm.enabled)
                    .filter_map(|alarm| alarm.snoozed_until.or(alarm.next_fire))
                    .min();
                let next_text = match next {
                    Some(next) => {
                        let delta = next
                            .signed_duration_since(*now)
                            .to_std()
                            .unwrap_or_default();
                        format!(
                            "Next Alarm: {} (in {})",
                            next.format("%H:%M"),
                            format::format_duration(delta, false)
                        )
                    }
                    None => "Next Alarm: None".to_string(),
                };
                ui.label(RichText::new(next_text).small());
                widgets::status_separator(ui);

                let active = snapshot.timers.iter().filter(|timer| timer.running).count();
                ui.label(RichText::new(format!("Active Timers: {active}")).small());
                widgets::status_separator(ui);

                let ram = ram_bytes
                    .map(format::format_mb)
                    .unwrap_or_else(|| "n/a".to_string());
                ui.label(RichText::new(format!("RAM: {ram}")).small());

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "uptime {}",
                            format::format_duration(snapshot.daemon_uptime, false)
                        ))
                        .small()
                        .color(theme::SHADOW),
                    );
                });
            });
        });
}
