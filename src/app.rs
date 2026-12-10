//! Main application: wires the daemon, tray, persisted config and tabbed UI.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local};
use crossbeam_channel::Receiver;
use eframe::egui;
use egui::Ui;
use tracing::warn;

use crate::clock::shift_system_time;
use crate::config::{AlarmConfig, Config, NtpConfig, Precision};
use crate::daemon::snapshot::Snapshot;
use crate::daemon::{DaemonCommand, DaemonHandle};
use crate::mem;
use crate::tray::{spawn_tray, TrayAction, TrayHandle};
use crate::ui::header;
use crate::ui::quick_bar::{self, QuickBarState};
use crate::ui::status_bar;
use crate::ui::tabs::{self, Tab, TabsState};
use crate::ui::{theme, widgets};

/// Debounce before a changed config is persisted.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(600);
/// How often the RAM figure is refreshed.
const RAM_REFRESH: Duration = Duration::from_secs(2);

/// The eframe application.
pub struct EfficientTimerApp {
    daemon: DaemonHandle,
    updates: Receiver<Snapshot>,
    snapshot: Snapshot,
    config: Config,
    config_path: PathBuf,
    last_saved: Config,
    save_armed_at: Option<Instant>,
    last_ntp_sent: NtpConfig,
    tabs: TabsState,
    quick: QuickBarState,
    tray: Option<TrayHandle>,
    /// True while the window is hidden in the tray.
    hidden: bool,
    /// True once the user chose Quit; allows the window to actually close.
    quit: bool,
    /// A "Hide to Tray" was requested from the File menu this frame.
    hide_requested: bool,
    /// Whether the About dialog is open.
    about_open: bool,
    ui_visible: Arc<AtomicBool>,
    startup_warning: Option<String>,
    ram_bytes: Option<u64>,
    ram_checked: Instant,
}

impl EfficientTimerApp {
    /// Build the app. Never fails: every subsystem degrades gracefully.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: Config,
        config_path: PathBuf,
        startup_warning: Option<String>,
    ) -> Self {
        theme::apply(&cc.egui_ctx);
        let ui_visible = Arc::new(AtomicBool::new(true));
        let (daemon, updates) =
            DaemonHandle::spawn(cc.egui_ctx.clone(), ui_visible.clone(), &config);
        let tray = Some(spawn_tray(cc.egui_ctx.clone()));
        Self {
            daemon,
            updates,
            snapshot: Snapshot::default(),
            last_ntp_sent: config.ntp.clone(),
            last_saved: config.clone(),
            config,
            config_path,
            save_armed_at: None,
            tabs: TabsState::default(),
            quick: QuickBarState::default(),
            tray,
            hidden: false,
            quit: false,
            hide_requested: false,
            about_open: false,
            ui_visible,
            startup_warning,
            ram_bytes: None,
            ram_checked: Instant::now(),
        }
    }

    fn precision(&self) -> Precision {
        self.config.display_precision
    }

    fn toggle_window(&mut self, ctx: &egui::Context) {
        if self.hidden {
            self.show_window(ctx);
        } else {
            self.hide_window(ctx);
        }
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        self.hidden = true;
        self.ui_visible.store(false, Ordering::Relaxed);
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        if self.hidden {
            self.hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.daemon.send(DaemonCommand::RequestSnapshot);
            ctx.request_repaint();
        }
    }

    fn handle_tray(&mut self, action: TrayAction, ctx: &egui::Context) {
        match action {
            TrayAction::ShowHide => self.toggle_window(ctx),
            TrayAction::QuickTimer => {
                self.daemon.send(DaemonCommand::TimerAdd {
                    name: "Quick 5 min".to_string(),
                    total: Duration::from_secs(300),
                    looping: false,
                    sound: None,
                    start: true,
                });
                self.show_window(ctx);
            }
            TrayAction::DismissAlert => self.daemon.send(DaemonCommand::AlertDismissAll),
            TrayAction::SnoozeAlert => {
                if let Some(alert) = self.snapshot.alerts.first() {
                    self.daemon.send(DaemonCommand::AlertSnooze(alert.id));
                }
            }
            TrayAction::Quit => {
                self.quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Mirror the daemon's alarm list (source of truth) into the persisted config.
    fn sync_alarms_to_config(&mut self) {
        if self.snapshot.generated_at.is_none() {
            return;
        }
        let derived: Vec<AlarmConfig> = self
            .snapshot
            .alarms
            .iter()
            .map(|alarm| AlarmConfig {
                hour: alarm.hour,
                minute: alarm.minute,
                label: alarm.label.clone(),
                days: alarm.days,
                sound: alarm
                    .sound
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned()),
                snooze_minutes: alarm.snooze_minutes,
                enabled: alarm.enabled,
            })
            .collect();
        if derived != self.config.alarms {
            self.config.alarms = derived;
        }
    }

    fn save_config(&mut self) {
        match self.config.save_atomic(&self.config_path) {
            Ok(()) => {
                self.last_saved = self.config.clone();
            }
            Err(err) => {
                warn!("could not save config: {err}");
                // Avoid a retry storm: only try again after the next change.
                self.last_saved = self.config.clone();
                self.quick.feedback = Some(quick_bar::Feedback {
                    text: format!("Could not save config: {err}"),
                    error: true,
                });
            }
        }
        self.save_armed_at = None;
    }

    fn push_ntp_settings_if_changed(&mut self) {
        if self.config.ntp != self.last_ntp_sent {
            self.daemon
                .send(DaemonCommand::NtpApplySettings(self.config.ntp.clone()));
            self.last_ntp_sent = self.config.ntp.clone();
        }
    }
}

impl eframe::App for EfficientTimerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.ui_visible
            .store(!self.hidden && !minimized, Ordering::Relaxed);

        // Close button hides to the tray; only Quit really closes.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }

        if let Some(tray) = &self.tray {
            let actions = tray.poll();
            for action in actions {
                self.handle_tray(action, ctx);
            }
        }

        while let Ok(snapshot) = self.updates.try_recv() {
            self.snapshot = snapshot;
        }

        if self.ram_checked.elapsed() >= RAM_REFRESH {
            self.ram_bytes = mem::process_memory_bytes();
            self.ram_checked = Instant::now();
        }

        self.sync_alarms_to_config();
        self.push_ntp_settings_if_changed();

        // Remember the real window size.
        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            let size = [rect.width(), rect.height()];
            if self.config.window_size != Some(size) {
                self.config.window_size = Some(size);
            }
        }

        // Debounced atomic persistence.
        if self.config != self.last_saved {
            if self.save_armed_at.is_none() {
                self.save_armed_at = Some(Instant::now());
            }
            if self
                .save_armed_at
                .is_some_and(|at| at.elapsed() >= SAVE_DEBOUNCE)
            {
                self.save_config();
            }
        } else {
            self.save_armed_at = None;
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        let now_wall = SystemTime::now();
        let now_local =
            DateTime::<Local>::from(shift_system_time(now_wall, self.snapshot.clock.offset_ms));
        let precision = self.precision();

        egui::Panel::top("header_panel")
            .frame(
                egui::Frame::new()
                    .fill(theme::WINDOW_BG)
                    .inner_margin(egui::Margin::symmetric(6, 4)),
            )
            .show(ui, |ui| {
                menu_bar(ui, self);
                header::show(ui, &self.snapshot, &now_local, precision, &self.daemon);
                ui.add_space(2.0);
                quick_bar::show(ui, &mut self.quick, &self.daemon, &mut self.tabs.active);
                if let Some(warning) = &self.startup_warning {
                    ui.label(
                        egui::RichText::new(warning.as_str())
                            .small()
                            .color(theme::ALERT_BG),
                    );
                }
            });

        egui::Panel::bottom("status_panel")
            .frame(egui::Frame::new().fill(theme::WINDOW_BG))
            .show(ui, |ui| {
                status_bar::show(ui, &self.snapshot, self.ram_bytes, &now_local);
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::WINDOW_BG)
                    .inner_margin(egui::Margin::same(6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for tab in Tab::ALL {
                        if widgets::tab_button(ui, tab.label(), self.tabs.active == tab).clicked() {
                            self.tabs.active = tab;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("v{}  ALPHA", env!("CARGO_PKG_VERSION")))
                                .small()
                                .color(theme::SHADOW),
                        );
                    });
                });
                ui.add_space(2.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tabs.active {
                        Tab::Timers => tabs::timers::show(
                            ui,
                            &mut self.tabs.timers,
                            &self.snapshot,
                            &self.daemon,
                            now,
                            &now_local,
                            precision,
                        ),
                        Tab::Alarms => tabs::alarms::show(
                            ui,
                            &mut self.tabs.alarms,
                            &self.snapshot,
                            &self.daemon,
                        ),
                        Tab::Stopwatch => tabs::stopwatch::show(
                            ui,
                            &mut self.tabs.stopwatch,
                            &self.snapshot,
                            &self.daemon,
                            now,
                        ),
                        Tab::World => tabs::world::show(
                            ui,
                            &mut self.tabs.world,
                            &mut self.config,
                            &now_local,
                            precision,
                        ),
                        Tab::Settings => tabs::settings::show(
                            ui,
                            &mut self.tabs.settings,
                            &self.snapshot,
                            &mut self.config,
                            &self.daemon,
                        ),
                    });
            });

        if self.about_open {
            egui::Window::new("About Efficient Timer")
                .collapsible(false)
                .resizable(false)
                .open(&mut self.about_open)
                .show(&ctx, |ui| {
                    ui.label(egui::RichText::new("Efficient Timer").strong().size(16.0));
                    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                    ui.label(
                        "Tactical desktop clock, alarm, timer, stopwatch and world clock suite.",
                    );
                    ui.label("Native Rust | eframe + egui (glow) | RFC 4330 SNTP | no telemetry");
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "MIT licensed - https://github.com/dp1x/efficient-timer",
                        )
                        .small()
                        .color(theme::SHADOW),
                    );
                });
        }

        if self.hide_requested {
            self.hide_requested = false;
            self.hide_window(&ctx);
        }
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // Adaptive repaint discipline. eframe never calls ui() while the window is
        // hidden, so nothing here runs (and nothing repaints) in tray mode.
        let interval = if self.snapshot.stopwatch.running()
            || precision.has_millis()
            || !self.snapshot.alerts.is_empty()
            || self.tabs.active == Tab::Stopwatch
        {
            Duration::from_millis(16)
        } else {
            match precision {
                Precision::HoursMinutes => Duration::from_secs(1),
                Precision::HoursMinutesSeconds => Duration::from_millis(200),
                Precision::HoursMinutesSecondsMillis => Duration::from_millis(16),
            }
        };
        ctx.request_repaint_after(interval);
    }
}

/// Classic menu bar: File (hide/quit), View (tabs), Help (about).
fn menu_bar(ui: &mut Ui, app: &mut EfficientTimerApp) {
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| {
            if ui.button("Hide to Tray").clicked() {
                app.hide_requested = true;
                ui.close();
            }
            ui.separator();
            if ui.button("Quit").clicked() {
                app.quit = true;
                ui.close();
            }
        });
        ui.menu_button("View", |ui| {
            for tab in Tab::ALL {
                let selected = app.tabs.active == tab;
                if ui.selectable_label(selected, tab.label()).clicked() {
                    app.tabs.active = tab;
                    ui.close();
                }
            }
        });
        ui.menu_button("Help", |ui| {
            if ui.button("About Efficient Timer").clicked() {
                app.about_open = true;
                ui.close();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precision_comes_from_config() {
        // Constructing the real App needs a GPU context, so only the pure
        // mapping between config and precision is exercised here.
        let config = Config::default();
        assert_eq!(config.display_precision, Precision::HoursMinutesSeconds);
        assert!(!config.display_precision.has_millis());
    }

    #[test]
    fn save_debounce_constant_is_sane() {
        assert!(SAVE_DEBOUNCE >= Duration::from_millis(100));
        assert!(SAVE_DEBOUNCE <= Duration::from_secs(5));
    }
}
