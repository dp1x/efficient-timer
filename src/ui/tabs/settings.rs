//! Settings tab: display precision, NTP suite, alerts and window options.
//!
//! Every wall time shown here comes from the `now` parameter, which the app
//! derives from the single authoritative NTP-corrected clock.

use chrono::{DateTime, Local};
use egui::{RichText, Ui};

use crate::clock::NtpState;
use crate::config::{Config, NtpMode, NtpServerChoice, Precision};
use crate::daemon::snapshot::Snapshot;
use crate::daemon::{CommandSink, DaemonCommand};
use crate::format;

use crate::ui::{theme, widgets};

/// Valid NTP polling interval range, in minutes.
const INTERVAL_RANGE: std::ops::RangeInclusive<u64> = 1..=1440;

/// Settings tab UI state.
#[derive(Debug, Default)]
pub struct SettingsState {
    interval_input: String,
    interval_for: Option<NtpMode>,
    interval_error: Option<String>,
}

/// Format the clock exactly as the header does, from the shared corrected time.
pub fn preview_clock(now: &DateTime<Local>, precision: Precision) -> String {
    format::format_clock(now, precision)
}

fn active_interval(config: &Config) -> u64 {
    match config.ntp.mode {
        NtpMode::SemiAutomatic => config.ntp.semi_interval_minutes,
        _ => config.ntp.auto_interval_minutes,
    }
}

fn set_active_interval(config: &mut Config, value: u64) {
    match config.ntp.mode {
        NtpMode::SemiAutomatic => config.ntp.semi_interval_minutes = value,
        _ => config.ntp.auto_interval_minutes = value,
    }
}

fn parse_interval(text: &str) -> Result<u64, &'static str> {
    match text.trim().parse::<u64>() {
        Ok(value) if INTERVAL_RANGE.contains(&value) => Ok(value),
        _ => Err("Enter 1..=1440 minutes"),
    }
}

/// Draw the settings tab.
pub fn show(
    ui: &mut Ui,
    state: &mut SettingsState,
    snapshot: &Snapshot,
    now: &DateTime<Local>,
    config: &mut Config,
    sink: &dyn CommandSink,
) {
    let size = ui.available_size();
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        egui::ScrollArea::vertical()
            .scroll_bar_visibility(
                egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden,
            )
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::probe::with_scope("settings-scroll", || {
                    // Clearance so the first group-box title is never clipped by
                    // the scroll viewport's top edge.
                    ui.add_space(10.0);
                    display_group(ui, config, now);
                    ui.add_space(5.0);
                    ntp_group(ui, config, snapshot, sink, state);
                    ui.add_space(5.0);
                    alerts_window_group(ui, config, sink);
                });
            });
    });
}

fn display_group(ui: &mut Ui, config: &mut Config, now: &DateTime<Local>) {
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
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::status_pane(ui, |ui| {
                    ui.label(
                        RichText::new(preview_clock(now, config.display_precision))
                            .font(theme::bold_font(20.0))
                            .color(theme::NAVY),
                    );
                });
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

fn ntp_group(
    ui: &mut Ui,
    config: &mut Config,
    snapshot: &Snapshot,
    sink: &dyn CommandSink,
    state: &mut SettingsState,
) {
    widgets::group_box(ui, "NTP Synchronization", |ui| {
        ui.horizontal(|ui| {
            for mode in NtpMode::ALL {
                if widgets::radio(ui, config.ntp.mode == mode, mode.label()).clicked() {
                    config.ntp.mode = mode;
                }
            }
            if config.ntp.mode == NtpMode::Off {
                ui.label(
                    RichText::new("(local clock only)")
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
            }
        });
        if matches!(config.ntp.mode, NtpMode::SemiAutomatic | NtpMode::Automatic) {
            interval_row(ui, config, state);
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
                widgets::input(
                    ui,
                    &mut config.ntp.custom_server,
                    "hostname, hostname:port or IP",
                    true,
                    220.0,
                );
                match config.ntp.server_spec() {
                    Ok((host, port)) => {
                        ui.label(
                            RichText::new(format!("-> {host}:{port}"))
                                .size(10.0)
                                .color(theme::OK_GREEN),
                        );
                    }
                    Err(err) => {
                        ui.label(RichText::new(err).size(10.0).color(theme::LED_RED));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            let can_sync = config.ntp.mode != NtpMode::Off;
            if widgets::button_enabled(ui, "Sync Now", can_sync).clicked() && can_sync {
                sink.send(DaemonCommand::NtpSyncNow);
            }
            status_well(ui, snapshot);
        });
        ui.label(
            RichText::new(
                "Internal NTP correction only - the OS taskbar clock is untouched without admin rights.",
            )
            .size(9.5)
            .color(theme::TEXT_MUTED),
        );
    });
}

fn interval_row(ui: &mut Ui, config: &mut Config, state: &mut SettingsState) {
    let mode = config.ntp.mode;
    if state.interval_for != Some(mode) {
        state.interval_for = Some(mode);
        state.interval_input = active_interval(config).to_string();
        state.interval_error = None;
    }
    ui.horizontal(|ui| {
        ui.label(if mode == NtpMode::SemiAutomatic {
            "Sync every"
        } else {
            "Base interval"
        });
        let response = widgets::input(ui, &mut state.interval_input, "15", true, 48.0);
        ui.label("min");
        if response.changed() {
            match parse_interval(&state.interval_input) {
                Ok(value) => {
                    state.interval_error = None;
                    set_active_interval(config, value);
                }
                Err(message) => state.interval_error = Some(message.to_string()),
            }
        }
        match &state.interval_error {
            Some(error) => {
                ui.label(RichText::new(error).size(10.0).color(theme::LED_RED));
            }
            None => {
                ui.label(
                    RichText::new("(backs off on failure, resyncs after sleep)")
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
            }
        }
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

fn status_well(ui: &mut Ui, snapshot: &Snapshot) {
    let clock = &snapshot.clock;
    let offset = if clock.state.has_offset() {
        format::format_offset_ms(clock.offset_ms)
    } else {
        "-".to_string()
    };
    let hover = widgets::status_pane(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::led(ui, led_for(clock.state));
            let response = ui.label(
                RichText::new(format!("{} {offset}", clock.state.badge()))
                    .font(theme::mono_font(10.0)),
            );
            if clock.state.has_offset() {
                ui.label(
                    RichText::new(format!("RTT {} ms", clock.rtt_ms))
                        .font(theme::mono_font(10.0))
                        .color(theme::TEXT_MUTED),
                );
            }
            response
        })
        .inner
    });
    let mut tooltip = match &clock.server {
        Some(server) => format!("Server: {server}"),
        None => "No NTP server contacted yet".to_string(),
    };
    if let Some(last) = clock.last_sync_wall {
        let local: DateTime<Local> = last.into();
        tooltip = format!("{tooltip}\nLast sync: {}", local.format("%H:%M:%S"));
    }
    if let Some(error) = &clock.last_error {
        tooltip = format!("{tooltip}\nLast error: {error}");
    }
    let _ = hover.on_hover_text(tooltip);
}

fn alerts_window_group(ui: &mut Ui, config: &mut Config, sink: &dyn CommandSink) {
    widgets::group_box(ui, "Alerts & Window", |ui| {
        ui.horizontal(|ui| {
            if widgets::button(ui, "Test Alert Chime").clicked() {
                sink.send(DaemonCommand::PreviewSound(None));
            }
            if widgets::button(ui, "Test Notification").clicked() {
                sink.send(DaemonCommand::TestNotification);
            }
        });
        widgets::checkbox(ui, &mut config.start_minimized, "Start minimized to tray");
        widgets::checkbox(ui, &mut config.native_frame, "Use native OS window frame");
        ui.label(
            RichText::new(
                "Alerts post a toast and flash the taskbar; audio falls back to visual without a device.",
            )
            .size(9.5)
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

    #[test]
    fn preview_uses_the_supplied_clock_and_no_other_source() {
        // The preview must be a pure function of the shared corrected time:
        // same input -> exact same text as the header clock formatting.
        let now = Local::now();
        for precision in Precision::ALL {
            assert_eq!(
                preview_clock(&now, precision),
                crate::format::format_clock(&now, precision)
            );
        }
        let later = now + chrono::Duration::milliseconds(157);
        assert_ne!(
            preview_clock(&now, Precision::HoursMinutesSecondsMillis),
            preview_clock(&later, Precision::HoursMinutesSecondsMillis),
            "a 157 ms difference must be visible in millisecond mode"
        );
    }

    #[test]
    fn interval_validation_accepts_only_the_documented_range() {
        assert_eq!(parse_interval("15"), Ok(15));
        assert_eq!(parse_interval(" 1440 "), Ok(1440));
        assert_eq!(parse_interval("1"), Ok(1));
        assert!(parse_interval("0").is_err());
        assert!(parse_interval("1441").is_err());
        assert!(parse_interval("abc").is_err());
        assert!(parse_interval("").is_err());
        assert!(parse_interval("-5").is_err());
    }
}
