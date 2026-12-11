//! Settings tab: display precision, NTP suite, alerts and window options.

use chrono::{DateTime, Local};
use egui::{RichText, Ui};

use crate::clock::NtpState;
use crate::config::{Config, NtpMode, NtpServerChoice, Precision};
use crate::daemon::snapshot::Snapshot;
use crate::daemon::{CommandSink, DaemonCommand};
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
    sink: &dyn CommandSink,
) {
    let size = ui.available_size();
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::probe::with_scope("settings-scroll", || {
                    display_group(ui, config);
                    ui.add_space(5.0);
                    ntp_group(ui, config, snapshot, sink);
                    ui.add_space(5.0);
                    alerts_group(ui, sink);
                    ui.add_space(5.0);
                    window_group(ui, config);
                });
            });
    });
}

fn display_group(ui: &mut Ui, config: &mut Config) {
    widgets::group_box(ui, "Display Precision", |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                for precision in Precision::ALL {
                    if widgets::radio(
                        ui,
                        config.display_precision == precision,
                        &format!("{}  ({})", precision.label(), precision.description()),
                    )
                    .clicked()
                    {
                        config.display_precision = precision;
                    }
                }
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Preview").size(10.0).color(theme::TEXT_MUTED));
                ui.label(
                    RichText::new(format::format_clock(
                        &Local::now(),
                        config.display_precision,
                    ))
                    .font(theme::bold_font(22.0))
                    .color(theme::NAVY),
                );
            });
        });
        if config.display_precision.has_millis() && config.ntp.mode == NtpMode::Off {
            ui.add_space(3.0);
            let inner = egui::Frame::new()
                .fill(theme::ALERT_BG)
                .inner_margin(egui::Margin::symmetric(6, 4))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            widgets::led(ui, theme::LED_RED);
                            ui.label(
                                RichText::new(
                                    "Millisecond precision without NTP will drift with your local crystal.",
                                )
                                .size(10.0),
                            );
                        });
                        ui.add_space(2.0);
                        if widgets::button(ui, "Enable Automatic NTP").clicked() {
                            config.ntp.mode = NtpMode::Automatic;
                        }
                    });
                });
            theme::paint_sunken_border(ui.painter(), inner.response.rect);
        }
    });
}

fn ntp_group(ui: &mut Ui, config: &mut Config, snapshot: &Snapshot, sink: &dyn CommandSink) {
    widgets::group_box(ui, "NTP Synchronization", |ui| {
        for mode in NtpMode::ALL {
            if widgets::radio(ui, config.ntp.mode == mode, mode.label()).clicked() {
                config.ntp.mode = mode;
            }
        }
        ui.label(
            RichText::new(config.ntp.mode.description())
                .size(10.0)
                .color(theme::TEXT_MUTED),
        );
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
                        RichText::new("(backs off on failure, resyncs after sleep)")
                            .size(10.0)
                            .color(theme::TEXT_MUTED),
                    );
                });
            }
            NtpMode::Off => {}
        }
        ui.add_space(3.0);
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
                widgets::input(
                    ui,
                    &mut config.ntp.custom_server,
                    "hostname, hostname:port or IP",
                    true,
                    220.0,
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
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            let can_sync = config.ntp.mode != NtpMode::Off;
            if widgets::button_enabled(ui, "Sync Now", can_sync).clicked() && can_sync {
                sink.send(DaemonCommand::NtpSyncNow);
            }
            if widgets::icon_button(ui, IconKind::Sync, can_sync, "Query the NTP server now")
                .clicked()
                && can_sync
            {
                sink.send(DaemonCommand::NtpSyncNow);
            }
            if !can_sync {
                ui.label(
                    RichText::new("(enable a sync mode first)")
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
            }
        });
        ui.add_space(3.0);
        status_panel(ui, snapshot);
    });
}

fn led_for(state: NtpState) -> egui::Color32 {
    match state {
        NtpState::Synced => theme::LED_GREEN,
        NtpState::Syncing | NtpState::Stale => theme::LED_AMBER,
        NtpState::Error => theme::LED_RED,
        NtpState::Off => theme::LED_OFF,
    }
}

fn status_panel(ui: &mut Ui, snapshot: &Snapshot) {
    let clock = &snapshot.clock;
    let inner = egui::Frame::new()
        .fill(theme::FIELD_BG)
        .inner_margin(egui::Margin::symmetric(5, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::led(ui, led_for(clock.state));
                ui.label(
                    RichText::new(format!("NTP: {}", clock.state.badge()))
                        .font(theme::bold_font(11.0)),
                );
            });
            status_row(
                ui,
                "Server",
                clock.server.clone().unwrap_or_else(|| "-".into()),
                theme::BLACK,
            );
            let offset = if clock.state.has_offset() {
                format::format_offset_ms(clock.offset_ms)
            } else {
                "-".to_string()
            };
            status_row(ui, "Offset", offset, theme::BLACK);
            status_row(
                ui,
                "RTT",
                if clock.state.has_offset() {
                    format!("{} ms", clock.rtt_ms)
                } else {
                    "-".to_string()
                },
                theme::BLACK,
            );
            let last = clock
                .last_sync_wall
                .map(|wall| {
                    let local: DateTime<Local> = wall.into();
                    local.format("%H:%M:%S").to_string()
                })
                .unwrap_or_else(|| "-".to_string());
            status_row(ui, "Last sync", last, theme::BLACK);
            if let Some(err) = &clock.last_error {
                ui.add(
                    egui::Label::new(RichText::new(err).size(10.0).color(theme::LED_RED)).wrap(),
                );
            }
        });
    theme::paint_sunken_border(ui.painter(), inner.response.rect);
}

fn status_row(ui: &mut Ui, key: &str, value: String, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [64.0, 14.0],
            egui::Label::new(RichText::new(key).size(10.0).color(theme::TEXT_MUTED)),
        );
        ui.add(egui::Label::new(RichText::new(value).size(10.0).color(color)).truncate());
    });
}

fn alerts_group(ui: &mut Ui, sink: &dyn CommandSink) {
    widgets::group_box(ui, "Alerts", |ui| {
        ui.horizontal(|ui| {
            if widgets::button(ui, "Test Alert Chime").clicked() {
                sink.send(DaemonCommand::PreviewSound(None));
            }
            if widgets::button(ui, "Test Notification").clicked() {
                sink.send(DaemonCommand::TestNotification);
            }
        });
        ui.label(
            RichText::new(
                "Alerts also post a desktop notification and flash the taskbar button; audio degrades to visual when no device exists.",
            )
            .size(10.0)
            .color(theme::TEXT_MUTED),
        );
    });
}

fn window_group(ui: &mut Ui, config: &mut Config) {
    widgets::group_box(ui, "Window", |ui| {
        widgets::checkbox(ui, &mut config.start_minimized, "Start minimized to tray");
        widgets::checkbox(ui, &mut config.native_frame, "Use native OS window frame");
        ui.label(
            RichText::new("Window options apply immediately and are saved automatically.")
                .size(10.0)
                .color(theme::TEXT_MUTED),
        );
    });
}

/// Whether the NTP state is healthy (used by tests and the header badge).
pub fn is_healthy(state: NtpState) -> bool {
    matches!(state, NtpState::Synced)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn every_state_has_an_led() {
        assert_eq!(led_for(NtpState::Synced), theme::LED_GREEN);
        assert_eq!(led_for(NtpState::Error), theme::LED_RED);
        assert_eq!(led_for(NtpState::Off), theme::LED_OFF);
        assert_eq!(led_for(NtpState::Syncing), theme::LED_AMBER);
        assert_eq!(led_for(NtpState::Stale), theme::LED_AMBER);
    }
}
