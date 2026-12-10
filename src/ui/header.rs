//! Persistent header: main clock, date, UTC line, NTP badge and alert banners.

use chrono::{DateTime, Local, Utc};
use egui::{RichText, Ui};

use crate::clock::NtpState;
use crate::config::Precision;
use crate::daemon::snapshot::{AlertView, Snapshot};
use crate::daemon::{DaemonCommand, DaemonHandle};
use crate::format;

use super::{theme, widgets};

/// Draw the header. Alert buttons dispatch daemon commands directly.
pub fn show(
    ui: &mut Ui,
    snapshot: &Snapshot,
    now: &DateTime<Local>,
    precision: Precision,
    daemon: &DaemonHandle,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format::format_clock(now, precision))
                .monospace()
                .size(30.0)
                .strong()
                .color(theme::NAVY),
        );
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.add_space(5.0);
            ui.label(RichText::new(format::format_date(now)).size(12.0));
            let utc = now.with_timezone(&Utc);
            ui.label(
                RichText::new(format!(
                    "UTC {}",
                    format::format_clock(&utc, Precision::HoursMinutesSeconds)
                ))
                .monospace()
                .size(11.0)
                .color(theme::SHADOW),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ntp_badge(ui, snapshot);
        });
    });
    if !snapshot.alerts.is_empty() {
        ui.add_space(2.0);
        for alert in &snapshot.alerts {
            alert_banner(ui, alert, daemon);
        }
    }
}

fn alert_banner(ui: &mut Ui, alert: &AlertView, daemon: &DaemonHandle) {
    egui::Frame::new()
        .fill(theme::ALERT_BG)
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}  {}  ({} ring)",
                        alert.kind.label(),
                        alert.label,
                        alert.fired_at.format("%H:%M")
                    ))
                    .color(theme::ALERT_TEXT)
                    .strong()
                    .monospace(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, "Snooze 5m").clicked() {
                        daemon.send(DaemonCommand::AlertSnooze(alert.id));
                    }
                    if widgets::button(ui, "Dismiss").clicked() {
                        daemon.send(DaemonCommand::AlertDismiss(alert.id));
                    }
                });
            });
        });
}

fn ntp_badge(ui: &mut Ui, snapshot: &Snapshot) {
    let clock = &snapshot.clock;
    let (text, color) = match clock.state {
        NtpState::Synced => (
            format!(
                "NTP SYNCED  {}  RTT {} ms",
                format::format_offset_ms(clock.offset_ms),
                clock.rtt_ms
            ),
            theme::OK_GREEN,
        ),
        NtpState::Syncing => ("NTP SYNCING".to_string(), theme::WARN_AMBER),
        NtpState::Stale => ("NTP STALE".to_string(), theme::WARN_AMBER),
        NtpState::Error => ("NTP ERROR".to_string(), theme::ALERT_BG),
        NtpState::Off => ("NTP OFF".to_string(), theme::SHADOW),
    };
    widgets::pill(ui, &text, color);
}
