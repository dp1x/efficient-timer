//! "Clock & Quick Command" group box: main clock, NTP status, quick input and
//! active alert banners.

use chrono::{DateTime, Local, Utc};
use egui::{RichText, Ui};

use crate::clock::NtpState;
use crate::config::Precision;
use crate::daemon::snapshot::{AlertKind, AlertView, Snapshot};
use crate::daemon::{CommandSink, DaemonCommand};
use crate::format;

use super::quick_bar::QuickBarState;
use super::tabs::Tab;
use super::{quick_bar, theme, widgets};

/// Show at most this many alert banners before collapsing to a summary row.
const MAX_ALERT_BANNERS: usize = 2;

/// LED color and readout text for the current NTP state.
fn ntp_readout(snapshot: &Snapshot) -> (egui::Color32, String) {
    match snapshot.clock.state {
        NtpState::Synced => (
            theme::LED_GREEN,
            format!(
                "NTP: Synced ({})",
                format::format_offset_ms(snapshot.clock.offset_ms)
            ),
        ),
        NtpState::Syncing => (theme::LED_AMBER, "NTP: Syncing...".to_string()),
        NtpState::Stale => (theme::LED_AMBER, "NTP: Stale".to_string()),
        NtpState::Error => (theme::LED_RED, "NTP: Error".to_string()),
        NtpState::Off => (theme::LED_OFF, "NTP: Off".to_string()),
    }
}

/// Draw the header group box.
pub fn show(
    ui: &mut Ui,
    snapshot: &Snapshot,
    now: &DateTime<Local>,
    precision: Precision,
    sink: &dyn CommandSink,
    quick: &mut QuickBarState,
    active_tab: &mut Tab,
) {
    widgets::group_box(ui, "Clock & Quick Command", |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format::format_clock(now, precision))
                    .font(theme::bold_font(26.0))
                    .color(theme::BLACK),
            );
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(RichText::new(format::format_date(now)).font(theme::ui_font(11.0)));
                let utc = now.with_timezone(&Utc);
                ui.label(
                    RichText::new(format!("UTC {}", format::format_clock(&utc, precision)))
                        .font(theme::mono_font(10.0))
                        .color(theme::TEXT_MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ntp_enabled = snapshot.clock.state != NtpState::Off;
                let sync = widgets::button_enabled(ui, "Sync", ntp_enabled);
                let sync = if ntp_enabled {
                    sync
                } else {
                    sync.on_hover_text("Enable NTP in Settings to synchronize")
                };
                if sync.clicked() {
                    sink.send(DaemonCommand::NtpSyncNow);
                }
                let (led_color, text) = ntp_readout(snapshot);
                let response = ui.label(
                    RichText::new(text)
                        .font(theme::mono_font(10.0))
                        .color(theme::BLACK),
                );
                let mut tooltip = String::from("NTP time synchronization");
                if let Some(server) = &snapshot.clock.server {
                    tooltip = format!("Server: {server}");
                }
                if snapshot.clock.state.has_offset() {
                    tooltip = format!("{tooltip}\nRTT: {} ms", snapshot.clock.rtt_ms);
                }
                if let Some(error) = &snapshot.clock.last_error {
                    tooltip = format!("{tooltip}\nLast error: {error}");
                }
                let _ = response.on_hover_text(tooltip);
                widgets::led(ui, led_color);
            });
        });
        ui.add_space(1.0);
        quick_bar::show(ui, quick, sink, active_tab, now);
        if !snapshot.alerts.is_empty() {
            ui.add_space(2.0);
            for alert in snapshot.alerts.iter().take(MAX_ALERT_BANNERS) {
                alert_row(ui, alert, sink);
            }
            if snapshot.alerts.len() > MAX_ALERT_BANNERS {
                let hidden = snapshot.alerts.len() - MAX_ALERT_BANNERS;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("+{hidden} more alert(s)"))
                            .size(10.0)
                            .color(theme::TEXT_MUTED),
                    );
                    if widgets::button(ui, "Dismiss All").clicked() {
                        sink.send(DaemonCommand::AlertDismissAll);
                    }
                });
            }
        }
    });
}

fn alert_row(ui: &mut Ui, alert: &AlertView, sink: &dyn CommandSink) {
    let fill = if alert.kind == AlertKind::Alarm {
        theme::ALERT_BG_HOT
    } else {
        theme::ALERT_BG
    };
    let inner = egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(5, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::led(ui, theme::LED_RED);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}  {}", alert.kind.label(), alert.label))
                            .font(theme::bold_font(11.0))
                            .color(theme::BLACK),
                    )
                    .truncate(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, "Snooze 5m").clicked() {
                        sink.send(DaemonCommand::AlertSnooze(alert.id));
                    }
                    if widgets::button(ui, "Dismiss").clicked() {
                        sink.send(DaemonCommand::AlertDismiss(alert.id));
                    }
                });
            });
        });
    theme::paint_sunken_border(ui.painter(), inner.response.rect);
    widgets::probe::record(widgets::Kind::AlertBanner, inner.response.rect);
}
