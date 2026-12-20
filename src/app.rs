//! Main application shell: classic window chrome, menus, daemon wiring.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::Receiver;
use eframe::egui;
use egui::Ui;
use tracing::warn;

use crate::clock::corrected_now;
use crate::config::{AlarmConfig, Config, NtpConfig, Precision};
use crate::daemon::snapshot::Snapshot;
use crate::daemon::{DaemonCommand, DaemonHandle};
use crate::mem::{self, MemoryReport};
use crate::tray::{spawn_tray, TrayAction, TrayHandle};
use crate::ui::header;
use crate::ui::quick_bar::QuickBarState;
use crate::ui::status_bar;
use crate::ui::tabs::{self, Tab, TabsState};
use crate::ui::{theme, widgets};

/// Debounce before a changed config is persisted.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(600);
/// How often the memory figures are refreshed.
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
    /// A "Hide to Tray" was requested this frame.
    hide_requested: bool,
    /// Hide in the tray on the first frame (Start Minimized).
    start_hidden_pending: bool,
    /// Whether the About dialog is open.
    about_open: bool,
    /// Mirror of `config.native_frame` used to detect changes.
    native_frame: bool,
    ui_visible: Arc<AtomicBool>,
    startup_warning: Option<String>,
    memory: Option<MemoryReport>,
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
            native_frame: config.native_frame,
            start_hidden_pending: config.start_minimized,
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
            memory: None,
            ram_checked: Instant::now(),
        }
    }

    fn precision(&self) -> Precision {
        self.config.display_precision
    }

    fn toggle_window(&mut self, ctx: &egui::Context) {
        let minimized = ctx.input(|input| input.viewport().minimized.unwrap_or(false));
        if self.hidden || minimized {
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
        self.hidden = false;
        // Restore from a minimized state before showing/focusing.
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.daemon.send(DaemonCommand::RequestSnapshot);
        ctx.request_repaint();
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
            // Resolved by the daemon: while hidden the UI snapshot is stale.
            TrayAction::DismissAlert => self.daemon.send(DaemonCommand::AlertDismissAll),
            TrayAction::SnoozeAlert => self.daemon.send(DaemonCommand::AlertSnoozeLatest),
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
                self.quick.feedback = Some(crate::ui::quick_bar::Feedback {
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

    fn apply_native_frame_if_changed(&mut self, ctx: &egui::Context) {
        if self.config.native_frame != self.native_frame {
            self.native_frame = self.config.native_frame;
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(self.native_frame));
        }
    }
}

/// Repaint cadence for the current display needs (zero idle spin).
fn repaint_interval(
    precision: Precision,
    stopwatch_running: bool,
    alerts_active: bool,
    tab: Tab,
) -> Duration {
    if stopwatch_running || alerts_active || tab == Tab::Stopwatch || precision.has_millis() {
        Duration::from_millis(16)
    } else {
        match precision {
            Precision::HoursMinutes => Duration::from_secs(1),
            Precision::HoursMinutesSeconds => Duration::from_millis(100),
            Precision::HoursMinutesSecondsMillis => Duration::from_millis(16),
        }
    }
}

impl eframe::App for EfficientTimerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.ui_visible
            .store(!self.hidden && !minimized, Ordering::Relaxed);

        if self.start_hidden_pending {
            self.start_hidden_pending = false;
            // Only hide when a tray exists to get the window back.
            if self.tray.is_some() {
                self.hide_window(ctx);
            }
        }

        // Close button hides to the tray; only Quit really closes.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }

        if let Some(tray) = &self.tray {
            for action in tray.poll() {
                self.handle_tray(action, ctx);
            }
        }

        while let Ok(snapshot) = self.updates.try_recv() {
            self.snapshot = snapshot;
        }

        if self.ram_checked.elapsed() >= RAM_REFRESH {
            self.memory = mem::process_memory();
            self.ram_checked = Instant::now();
        }

        self.sync_alarms_to_config();
        self.push_ntp_settings_if_changed();
        self.apply_native_frame_if_changed(ctx);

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
        // Every displayed wall time derives from this single corrected source.
        let now_local = corrected_now(now_wall, self.snapshot.clock.offset_ms);
        let precision = self.precision();
        let focused = ctx.input(|input| input.focused);

        // ---- Top chrome: titlebar, menu bar, clock & quick command ----
        egui::Panel::top("top_chrome")
            .frame(
                egui::Frame::new()
                    .fill(theme::FACE)
                    .inner_margin(egui::Margin::same(2)),
            )
            .show(ui, |ui| {
                if !self.native_frame {
                    let title = format!("Efficient Timer v{}", env!("CARGO_PKG_VERSION"));
                    let bar = widgets::titlebar(ui, &title, focused);
                    if bar.dragged {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if bar.double_clicked {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Maximized(!bar.maximized));
                    }
                    if bar.minimize {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    if bar.maximize {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Maximized(!bar.maximized));
                    }
                    if bar.close {
                        self.hide_requested = true;
                    }
                }
                menu_bar(ui, self);
                widgets::etched_divider(ui);
                ui.add_space(2.0);
                header::show(
                    ui,
                    &self.snapshot,
                    &now_local,
                    precision,
                    &self.daemon,
                    &mut self.quick,
                    &mut self.tabs.active,
                );
                if let Some(warning) = &self.startup_warning {
                    ui.label(
                        egui::RichText::new(warning)
                            .size(10.0)
                            .color(theme::LED_RED),
                    );
                }
            });

        // ---- Bottom status bar: declared BEFORE the central panel so it is
        // always pinned to the bottom edge ----
        egui::Panel::bottom("status_bar")
            .frame(egui::Frame::new().fill(theme::FACE))
            .show(ui, |ui| {
                status_bar::show(ui, &self.snapshot, self.memory, &now_local);
            });

        // ---- Workspace: connected tab strip + raised body ----
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::FACE)
                    .inner_margin(egui::Margin::same(3)),
            )
            .show(ui, |ui| {
                let labels: Vec<&str> = Tab::ALL.iter().map(|tab| tab.label()).collect();
                let active = Tab::ALL
                    .iter()
                    .position(|tab| *tab == self.tabs.active)
                    .unwrap_or(0);
                let strip = widgets::tab_strip(ui, &labels, active);
                if let Some(tab) = strip.clicked.and_then(|index| Tab::ALL.get(index)) {
                    self.tabs.active = *tab;
                }
                // Clearance so the selected tab can never cover a group-box title.
                ui.add_space(10.0);
                widgets::raised_body(ui, |ui| {
                    // Keep every group-box title clear of the pane's top bevel.
                    ui.add_space(6.0);
                    match self.tabs.active {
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
                            &now_local,
                            &mut self.config,
                            &self.daemon,
                        ),
                    }
                });
                strip.paint_selected(ui.painter());
            });

        if self.about_open {
            egui::Window::new("About Efficient Timer")
                .collapsible(false)
                .resizable(false)
                .open(&mut self.about_open)
                .show(&ctx, |ui| {
                    ui.label(egui::RichText::new("Efficient Timer").font(theme::bold_font(14.0)));
                    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                    ui.label(
                        "Tactical desktop clock, alarm, timer, stopwatch and world clock suite.",
                    );
                    ui.label(
                        egui::RichText::new(
                            "Native Rust | eframe + egui (glow) | RFC 4330 SNTP | no telemetry",
                        )
                        .size(10.0),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("MIT licensed - github.com/dp1x/efficient-timer")
                            .size(10.0)
                            .color(theme::TEXT_MUTED),
                    );
                });
        }

        if !self.native_frame {
            resize_handles(ui);
        }

        if self.hide_requested {
            self.hide_requested = false;
            self.hide_window(&ctx);
        }
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // eframe never calls ui() while the window is hidden, so this cadence
        // only runs when there is something to show. While minimized, do not
        // schedule any wakeups at all.
        let minimized = ctx.input(|input| input.viewport().minimized.unwrap_or(false));
        if !minimized {
            ctx.request_repaint_after(repaint_interval(
                precision,
                self.snapshot.stopwatch.running(),
                !self.snapshot.alerts.is_empty(),
                self.tabs.active,
            ));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.config != self.last_saved {
            self.save_config();
        }
    }
}

/// Classic menu bar: File (hide/quit), View (tabs, native frame), Help (about).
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
            ui.separator();
            ui.checkbox(&mut app.config.native_frame, "Native OS Frame");
        });
        ui.menu_button("Help", |ui| {
            if ui.button("About Efficient Timer").clicked() {
                app.about_open = true;
                ui.close();
            }
        });
    });
}

/// Invisible drag zones along the borderless window edges.
fn resize_handles(ui: &mut Ui) {
    use egui::{CursorIcon, Id, Pos2, Rect, ResizeDirection, Sense};

    let screen = ui.ctx().content_rect();
    const T: f32 = 5.0;
    let (l, r, t, b) = (screen.left(), screen.right(), screen.top(), screen.bottom());
    let zones: [(ResizeDirection, Rect, CursorIcon); 8] = [
        (
            ResizeDirection::North,
            Rect::from_min_max(Pos2::new(l + T, t), Pos2::new(r - T, t + T)),
            CursorIcon::ResizeNorth,
        ),
        (
            ResizeDirection::South,
            Rect::from_min_max(Pos2::new(l + T, b - T), Pos2::new(r - T, b)),
            CursorIcon::ResizeSouth,
        ),
        (
            ResizeDirection::West,
            Rect::from_min_max(Pos2::new(l, t + T), Pos2::new(l + T, b - T)),
            CursorIcon::ResizeWest,
        ),
        (
            ResizeDirection::East,
            Rect::from_min_max(Pos2::new(r - T, t + T), Pos2::new(r, b - T)),
            CursorIcon::ResizeEast,
        ),
        (
            ResizeDirection::NorthWest,
            Rect::from_min_max(Pos2::new(l, t), Pos2::new(l + T, t + T)),
            CursorIcon::ResizeNorthWest,
        ),
        (
            ResizeDirection::NorthEast,
            Rect::from_min_max(Pos2::new(r - T, t), Pos2::new(r, t + T)),
            CursorIcon::ResizeNorthEast,
        ),
        (
            ResizeDirection::SouthWest,
            Rect::from_min_max(Pos2::new(l, b - T), Pos2::new(l + T, b)),
            CursorIcon::ResizeSouthWest,
        ),
        (
            ResizeDirection::SouthEast,
            Rect::from_min_max(Pos2::new(r - T, b - T), Pos2::new(r, b)),
            CursorIcon::ResizeSouthEast,
        ),
    ];
    for (index, (direction, rect, cursor)) in zones.into_iter().enumerate() {
        let response = ui.interact(rect, Id::unique(("resize-edge", index)), Sense::drag());
        if response.hovered() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if response.drag_started() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repaint_cadence_follows_precision() {
        assert_eq!(
            repaint_interval(Precision::HoursMinutes, false, false, Tab::Timers),
            Duration::from_secs(1)
        );
        assert_eq!(
            repaint_interval(Precision::HoursMinutesSeconds, false, false, Tab::Timers),
            Duration::from_millis(100)
        );
        assert_eq!(
            repaint_interval(
                Precision::HoursMinutesSecondsMillis,
                false,
                false,
                Tab::Timers
            ),
            Duration::from_millis(16)
        );
    }

    #[test]
    fn repaint_cadence_accelerates_for_live_widgets() {
        assert_eq!(
            repaint_interval(Precision::HoursMinutes, true, false, Tab::Timers),
            Duration::from_millis(16)
        );
        assert_eq!(
            repaint_interval(Precision::HoursMinutes, false, true, Tab::Timers),
            Duration::from_millis(16)
        );
        assert_eq!(
            repaint_interval(Precision::HoursMinutes, false, false, Tab::Stopwatch),
            Duration::from_millis(16)
        );
    }

    #[test]
    fn save_debounce_constant_is_sane() {
        assert!(SAVE_DEBOUNCE >= Duration::from_millis(100));
        assert!(SAVE_DEBOUNCE <= Duration::from_secs(5));
    }
}
