//! Settings tab: display precision, NTP suite, alerts and about.

use chrono::{DateTime, Local};
use egui::{RichText, TextEdit, Ui};

use crate::clock::NtpState;
use crate::config::{Config, NtpMode, NtpServerChoice, Precision};
use crate::daemon::snapshot::Snapshot;
use crate::daemon::{DaemonCommand, DaemonHandle};
use crate::format;

use crate::ui::widgets::IconKind;
use crate::ui::{theme, widgets};

/// Settings tab UI state.
#[derive(Debug, Default)]
pub struct SettingsState {}

/// Draw the settings tab.
pub fn show(
    ui: &mut Ui,
    _state: &mut SettingsState,
    snapshot: &Snapshot,
    config: &mut Config,
    daemon: &DaemonHandle,
) {
    let size = ui.available_size();
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                display_group(ui, config);
                ntp_group(ui, config, snapshot, daemon);
                alerts_group(ui, daemon);
                about_group(ui);
            });
    });
}

fn display_group(ui: &mut Ui, config: &mut Config) {
    widgets::group_box(ui, "Display Precision", |ui| {
        for precision in Precision::ALL {
            if widgets::radio(
                ui,
                config.display_precision == precision,
                &format!("{} - {}", precision.label(), precision.description()),
            )
            .clicked()
            {
                config.display_precision = precision;
            }
        }
        if config.display_precision.has_millis() && config.ntp.mode == NtpMode::Off {
            ui.add_space(2.0);
            let inner = egui::Frame::new()
                .fill(theme::ALERT_BG)
                .inner_margin(egui::Margin::symmetric(5, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        widgets::led(ui, theme::LED_RED);
                        ui.label(
                            RichText::new(
                                "Millisecond precision enabled: enable NTP synchronization below to prevent local crystal drift",
                            )
                            .size(10.0),
                        );
                        if widgets::button(ui, "Enable Auto NTP").clicked() {
                            config.ntp.mode = NtpMode::Automatic;
                        }
                    });
                });
            theme::paint_sunken_border(ui.painter(), inner.response.rect);
        }
    });
}

fn ntp_group(ui: &mut Ui, config: &mut Config, snapshot: &Snapshot, daemon: &DaemonHandle) {
    widgets::group_box(ui, "NTP Time Synchronization", |ui| {
        for mode in NtpMode::ALL {
            if widgets::radio(
                ui,
                config.ntp.mode == mode,
                &format!("{} - {}", mode.label(), mode.description()),
            )
            .clicked()
            {
                config.ntp.mode = mode;
            }
        }
        match config.ntp.mode {
            NtpMode::SemiAutomatic => {
                ui.horizontal(|ui| {
                    ui.label("Sync every");
                    ui.add(
                        egui::DragValue::new(&mut config.ntp.semi_interval_minutes)
                            .range(1..=1440)
                            .suffix(" min"),
                    );
                });
            }
            NtpMode::Automatic => {
                ui.horizontal(|ui| {
                    ui.label("Base interval");
                    ui.add(
                        egui::DragValue::new(&mut config.ntp.auto_interval_minutes)
                            .range(1..=240)
                            .suffix(" min"),
                    );
                    ui.label(
                        RichText::new("(backs off on failure)")
                            .size(10.0)
                            .color(theme::TEXT_MUTED),
                    );
                });
            }
            NtpMode::Off => {
                ui.label(
                    RichText::new("No network traffic; the local clock is used as-is.")
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
            }
        }
        ui.horizontal(|ui| {
            ui.label("Server");
            for choice in NtpServerChoice::ALL {
                if widgets::radio(ui, config.ntp.server == choice, choice.label()).clicked() {
                    config.ntp.server = choice;
                }
            }
        });
        if config.ntp.server == NtpServerChoice::Custom {
            ui.horizontal(|ui| {
                ui.label("Endpoint");
                ui.add(
                    TextEdit::singleline(&mut config.ntp.custom_server)
                        .desired_width(200.0)
                        .hint_text("hostname, hostname:port or IP"),
                );
            });
            match config.ntp.server_spec() {
                Ok((host, port)) => {
                    ui.label(
                        RichText::new(format!("Resolves to {host}:{port}"))
                            .size(10.0)
                            .color(theme::OK_GREEN),
                    );
                }
                Err(err) => {
                    ui.label(RichText::new(err).size(10.0).color(theme::LED_RED));
                }
            }
        }
        ui.horizontal(|ui| {
            let can_sync = config.ntp.mode != NtpMode::Off;
            if widgets::button_enabled(ui, "Sync Now", can_sync).clicked() && can_sync {
                daemon.send(DaemonCommand::NtpSyncNow);
            }
            if widgets::icon_button(ui, IconKind::Sync, can_sync, "Query the NTP server now")
                .clicked()
                && can_sync
            {
                daemon.send(DaemonCommand::NtpSyncNow);
            }
            if !can_sync {
                ui.label(
                    RichText::new("(enable a sync mode first)")
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
            }
        });
        ui.label(
            RichText::new(sync_status(snapshot))
                .size(10.0)
                .color(theme::TEXT_MUTED),
        );
    });
}

fn alerts_group(ui: &mut Ui, daemon: &DaemonHandle) {
    widgets::group_box(ui, "Alerts", |ui| {
        ui.horizontal(|ui| {
            if widgets::button(ui, "Test Alert Chime").clicked() {
                daemon.send(DaemonCommand::PreviewSound(None));
            }
            widgets::icon_button(ui, IconKind::Bell, true, "Play the alert chime");
            ui.label(
                RichText::new("Alerts also post a desktop notification; audio degrades to visual when no device exists.")
                    .size(10.0)
                    .color(theme::TEXT_MUTED),
            );
        });
    });
}

fn about_group(ui: &mut Ui) {
    widgets::group_box(ui, "About", |ui| {
        ui.label(
            RichText::new("Efficient Timer")
                .font(theme::bold_font(12.0))
                .color(theme::BLACK),
        );
        ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
        ui.label(
            RichText::new(
                "Native Rust tactical clock suite - eframe/egui (glow), RFC 4330 SNTP, no telemetry.",
            )
            .size(10.0),
        );
        ui.label(
            RichText::new("MIT licensed - github.com/dp1x/efficient-timer")
                .size(10.0)
                .color(theme::TEXT_MUTED),
        );
    });
}

fn sync_status(snapshot: &Snapshot) -> String {
    let clock = &snapshot.clock;
    let mut parts = vec![format!("State: {}", clock.state.badge())];
    if let Some(server) = &clock.server {
        parts.push(format!("Server: {server}"));
    }
    if clock.state.has_offset() {
        parts.push(format!(
            "Offset: {}",
            format::format_offset_ms(clock.offset_ms)
        ));
        parts.push(format!("RTT: {} ms", clock.rtt_ms));
    }
    if let Some(last) = clock.last_sync_wall {
        let local: DateTime<Local> = last.into();
        parts.push(format!("Last sync: {}", local.format("%H:%M:%S")));
    }
    if let Some(err) = &clock.last_error {
        parts.push(format!("Last error: {err}"));
    }
    parts.join("  |  ")
}

/// Whether the NTP state is healthy (used by tests and the header badge).
pub fn is_healthy(state: NtpState) -> bool {
    matches!(state, NtpState::Synced)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_status_without_data_is_off() {
        let snapshot = Snapshot::default();
        let text = sync_status(&snapshot);
        assert!(text.contains("OFF"), "got {text}");
    }

    #[test]
    fn health_only_for_synced() {
        assert!(is_healthy(NtpState::Synced));
        for state in [
            NtpState::Off,
            NtpState::Syncing,
            NtpState::Stale,
            NtpState::Error,
        ] {
            assert!(!is_healthy(state));
        }
    }
}
