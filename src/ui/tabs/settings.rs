//! Settings tab: display precision, NTP synchronization suite, sound and about.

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
    widgets::section(ui, "Display Precision");
    for precision in Precision::ALL {
        ui.radio_value(
            &mut config.display_precision,
            precision,
            format!("{} - {}", precision.label(), precision.description()),
        );
    }
    if config.display_precision.has_millis() && config.ntp.mode == NtpMode::Off {
        ui.add_space(2.0);
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(0xFF, 0xF4, 0xC0))
            .stroke(egui::Stroke::new(1.0, theme::WARN_AMBER))
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            "Millisecond precision enabled: enable NTP synchronization below to prevent local crystal drift",
                        )
                        .color(theme::WARN_AMBER)
                        .small(),
                    );
                    if widgets::button(ui, "Enable Auto NTP").clicked() {
                        config.ntp.mode = NtpMode::Automatic;
                    }
                });
            });
    }

    widgets::section(ui, "NTP Time Synchronization");
    for mode in NtpMode::ALL {
        ui.radio_value(
            &mut config.ntp.mode,
            mode,
            format!("{} - {}", mode.label(), mode.description()),
        );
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
                    RichText::new("(backs off on failure, resyncs after sleep/wake)")
                        .small()
                        .color(theme::SHADOW),
                );
            });
        }
        NtpMode::Off => {}
    }
    ui.horizontal(|ui| {
        ui.label("Server");
        for choice in NtpServerChoice::ALL {
            ui.radio_value(&mut config.ntp.server, choice, choice.label());
        }
    });
    if config.ntp.server == NtpServerChoice::Custom {
        ui.horizontal(|ui| {
            ui.label("Endpoint");
            ui.add(
                TextEdit::singleline(&mut config.ntp.custom_server)
                    .desired_width(220.0)
                    .hint_text("hostname, hostname:port or IP"),
            );
        });
        match config.ntp.server_spec() {
            Ok((host, port)) => {
                ui.label(
                    RichText::new(format!("Resolves to {host}:{port}"))
                        .small()
                        .color(theme::OK_GREEN),
                );
            }
            Err(err) => {
                ui.label(RichText::new(err).small().color(theme::ALERT_BG));
            }
        }
    }
    ui.horizontal(|ui| {
        if widgets::button(ui, "Sync Now").clicked() {
            daemon.send(DaemonCommand::NtpSyncNow);
        }
        if widgets::icon_button(ui, IconKind::Sync, true, "Query the NTP server now").clicked() {
            daemon.send(DaemonCommand::NtpSyncNow);
        }
        ui.label(RichText::new(sync_status(snapshot)).small());
    });
    if config.ntp.mode == NtpMode::Off {
        ui.label(
            RichText::new(
                "NTP is off: the local system clock is used as-is (manual sync still works).",
            )
            .small()
            .color(theme::SHADOW),
        );
    }

    widgets::section(ui, "Alerts");
    ui.horizontal(|ui| {
        if widgets::button(ui, "Test chime").clicked() {
            daemon.send(DaemonCommand::PreviewSound(None));
        }
        ui.label(
            RichText::new("Alerts also post a desktop notification; audio degrades to visual when no device exists.")
                .small()
                .color(theme::SHADOW),
        );
    });

    widgets::section(ui, "About");
    ui.label(format!(
        "Efficient Timer {} - single-binary native Rust desktop clock, alarm, timer, stopwatch and world clock suite.",
        env!("CARGO_PKG_VERSION")
    ));
    ui.label(
        RichText::new("Monotonic timing daemon | RFC 4330 SNTP | no telemetry")
            .small()
            .color(theme::SHADOW),
    );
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
