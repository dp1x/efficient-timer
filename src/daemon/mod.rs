//! Decoupled timing and alert daemon thread.
//!
//! The daemon owns the timing engine and runs independently of the GUI event
//! loop: hiding the window to the tray never pauses timers, alarms or NTP.
//! Bounded channels carry commands in and snapshots out; the GUI is woken with
//! `egui::Context::request_repaint()` only while it is visible.

pub mod engine;
pub mod snapshot;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender, TrySendError};
use tracing::{debug, info, warn};

use crate::audio::{spawn_audio_worker, AudioHandle};
use crate::config::Config;
use crate::ntp::client::{self, ServerSpec};

pub use engine::{AlarmSpec, DaemonCommand, Effect, Engine};
use snapshot::Snapshot;

/// Capacity of the UI -> daemon command queue.
pub const COMMAND_QUEUE: usize = 256;
/// Capacity of the daemon -> UI snapshot queue. Snapshots carry deep clones,
/// so the queue is deliberately shallow - the UI only ever needs the latest.
pub const UPDATE_QUEUE: usize = 4;
/// Capacity of the NTP request queue.
pub const NTP_QUEUE: usize = 8;

/// Handle used by the UI to talk to the daemon. Dropping it stops the daemon.
pub struct DaemonHandle {
    tx: Sender<DaemonCommand>,
    join: Option<JoinHandle<()>>,
}

impl DaemonHandle {
    /// Start the daemon. Returns the command handle and the snapshot receiver.
    pub fn spawn(
        ctx: egui::Context,
        ui_visible: Arc<AtomicBool>,
        config: &Config,
    ) -> (Self, Receiver<Snapshot>) {
        let (cmd_tx, cmd_rx) = bounded(COMMAND_QUEUE);
        let (update_tx, update_rx) = bounded(UPDATE_QUEUE);
        let audio = spawn_audio_worker();
        let ntp = NtpWorker::spawn(cmd_tx.clone());
        let config = config.clone();
        let thread_tx = cmd_tx.clone();
        let join = std::thread::Builder::new()
            .name("timing-daemon".into())
            .spawn(move || {
                run_daemon(
                    cmd_rx, thread_tx, update_tx, audio, ntp, ctx, ui_visible, &config,
                )
            })
            .ok();
        (Self { tx: cmd_tx, join }, update_rx)
    }

    /// Queue a command. Waits briefly if the queue is full; never panics and
    /// never blocks the UI thread indefinitely.
    pub fn send(&self, command: DaemonCommand) {
        match self.tx.send_timeout(command, Duration::from_secs(1)) {
            Ok(()) => {}
            Err(crossbeam_channel::SendTimeoutError::Timeout(command)) => {
                warn!("timing daemon is busy; command dropped: {command:?}");
            }
            Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => {
                warn!("timing daemon is not running; command dropped");
            }
        }
    }

    /// Clone the raw command sender (used by stress tests).
    pub fn sender(&self) -> Sender<DaemonCommand> {
        self.tx.clone()
    }
}

/// Everything the UI needs to talk to the timing backend.
pub trait CommandSink {
    fn send(&self, command: DaemonCommand);
}

impl CommandSink for DaemonHandle {
    fn send(&self, command: DaemonCommand) {
        // Fully qualified to call the inherent method, not this trait method.
        DaemonHandle::send(self, command);
    }
}

/// Test sink that records commands instead of delivering them.
#[cfg(test)]
#[derive(Default)]
pub struct NoopSink {
    pub sent: std::cell::RefCell<Vec<DaemonCommand>>,
}

#[cfg(test)]
impl CommandSink for NoopSink {
    fn send(&self, command: DaemonCommand) {
        self.sent.borrow_mut().push(command);
    }
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(DaemonCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Dedicated NTP worker so DNS lookups and UDP timeouts never stall the daemon.
struct NtpWorker {
    tx: Sender<NtpRequest>,
    _join: Option<JoinHandle<()>>,
}

struct NtpRequest {
    server: ServerSpec,
    timeout: Duration,
}

impl NtpWorker {
    fn spawn(result_tx: Sender<DaemonCommand>) -> Self {
        let (tx, rx) = bounded::<NtpRequest>(NTP_QUEUE);
        let join = std::thread::Builder::new()
            .name("ntp-worker".into())
            .spawn(move || {
                while let Ok(request) = rx.recv() {
                    let result = client::query(&request.server, request.timeout)
                        .map_err(|err| err.to_string());
                    let message = DaemonCommand::NtpResult {
                        server: request.server.display(),
                        result,
                    };
                    if result_tx.send(message).is_err() {
                        break;
                    }
                }
            })
            .ok();
        Self { tx, _join: join }
    }

    /// Queue a query. Returns false when the worker is gone.
    fn request(&self, server: ServerSpec) -> bool {
        self.tx
            .try_send(NtpRequest {
                server,
                timeout: client::DEFAULT_TIMEOUT,
            })
            .is_ok()
    }
}

#[allow(clippy::too_many_arguments)]
fn run_daemon(
    cmd_rx: Receiver<DaemonCommand>,
    cmd_tx: Sender<DaemonCommand>,
    update_tx: Sender<Snapshot>,
    audio: AudioHandle,
    ntp: NtpWorker,
    ctx: egui::Context,
    ui_visible: Arc<AtomicBool>,
    config: &Config,
) {
    let start = Instant::now();
    let mut engine = Engine::new(config, start, SystemTime::now());
    let mut last_snapshot = start.checked_sub(Duration::from_secs(2)).unwrap_or(start);
    let mut dirty = true;
    loop {
        let now = Instant::now();
        let wall = SystemTime::now();
        let effects = engine.tick(now, wall);
        // Any effect implies a state change worth showing (alert fired, NTP
        // started, audio stopped...): never lose it to the periodic throttle.
        dirty |= !effects.is_empty();
        apply_effects(effects, &audio, &ntp, &cmd_tx, &ctx, &ui_visible);

        let visible = ui_visible.load(Ordering::Relaxed);
        if visible && (dirty || now.duration_since(last_snapshot) >= Duration::from_secs(1)) {
            if publish(&engine, &update_tx, &ctx, now) {
                last_snapshot = now;
                dirty = false;
            }
        } else if !visible {
            // Nothing is sent while hidden; the UI requests a fresh snapshot
            // when it becomes visible again.
            dirty = false;
        }

        let mut wait = engine.next_wait(now);
        if dirty && visible {
            // A pending publish must be retried promptly even without deadlines.
            let retry = Duration::from_millis(100);
            wait = Some(wait.map_or(retry, |current| current.min(retry)));
        }
        let command = match wait {
            Some(wait) if wait.is_zero() => cmd_rx.try_recv().ok(),
            Some(wait) => match cmd_rx.recv_timeout(wait) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match cmd_rx.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            },
        };
        let Some(command) = command else { continue };
        match command {
            DaemonCommand::Shutdown => break,
            DaemonCommand::RequestSnapshot => {
                let now = Instant::now();
                if publish(&engine, &update_tx, &ctx, now) {
                    last_snapshot = now;
                    dirty = false;
                }
            }
            other => {
                let now = Instant::now();
                let wall = SystemTime::now();
                let effects = engine.handle(other, now, wall);
                apply_effects(effects, &audio, &ntp, &cmd_tx, &ctx, &ui_visible);
                dirty = true;
            }
        }
    }
    info!("timing daemon stopped");
}

/// Send a snapshot to the UI. Returns false when the queue was full so the
/// caller keeps the pending state for a retry instead of dropping it.
fn publish(
    engine: &Engine,
    update_tx: &Sender<Snapshot>,
    ctx: &egui::Context,
    now: Instant,
) -> bool {
    match update_tx.try_send(engine.snapshot(now)) {
        Ok(()) => {
            ctx.request_repaint();
            true
        }
        Err(TrySendError::Full(_)) => {
            ctx.request_repaint();
            false
        }
        Err(TrySendError::Disconnected(_)) => {
            debug!("UI snapshot receiver is gone");
            false
        }
    }
}

fn apply_effects(
    effects: Vec<Effect>,
    audio: &AudioHandle,
    ntp: &NtpWorker,
    cmd_tx: &Sender<DaemonCommand>,
    ctx: &egui::Context,
    ui_visible: &AtomicBool,
) {
    for effect in effects {
        match effect {
            Effect::PlayAlert { sound, looping } => audio.play_alert(sound, looping),
            Effect::PreviewSound(sound) => audio.preview(sound),
            Effect::StopAudio => audio.stop(),
            Effect::Notify { title, body } => {
                // Toast delivery can be suppressed by Windows Focus Assist, so
                // also flash the taskbar button when the window is not visible.
                if !ui_visible.load(Ordering::Relaxed) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Critical,
                    ));
                }
                std::thread::spawn(move || {
                    let mut notification = notify_rust::Notification::new();
                    notification
                        .summary(&title)
                        .body(&body)
                        .appname("Efficient Timer");
                    if let Err(err) = notification.show() {
                        debug!("desktop notification unavailable: {err}");
                    }
                });
            }
            Effect::StartNtp { server } => {
                if !ntp.request(server.clone()) {
                    // Never block the daemon on its own command queue.
                    let _ = cmd_tx.try_send(DaemonCommand::NtpResult {
                        server: server.display(),
                        result: Err("NTP worker unavailable".to_string()),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::NtpMode;

    fn offline_config() -> Config {
        let mut config = Config::default();
        config.ntp.mode = NtpMode::Off;
        config
    }

    #[test]
    fn daemon_processes_concurrent_command_storm() {
        let ctx = egui::Context::default();
        let visible = Arc::new(AtomicBool::new(true));
        let (handle, updates) = DaemonHandle::spawn(ctx, visible, &offline_config());

        let mut workers = Vec::new();
        for worker in 0..4u32 {
            let sender = handle.sender();
            workers.push(std::thread::spawn(move || {
                for i in 0..200u32 {
                    sender
                        .send(DaemonCommand::TimerAdd {
                            name: format!("t{worker}-{i}"),
                            total: Duration::from_secs(3600),
                            looping: false,
                            sound: None,
                            start: i % 2 == 0,
                        })
                        .expect("daemon alive");
                    sender
                        .send(DaemonCommand::StopwatchStart)
                        .expect("daemon alive");
                }
            }));
        }
        for worker in workers {
            worker.join().expect("worker thread");
        }

        // Drain queued snapshots, then request a fresh one.
        while updates.try_recv().is_ok() {}
        handle.send(DaemonCommand::RequestSnapshot);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut final_snapshot = None;
        while Instant::now() < deadline {
            match updates.recv_timeout(Duration::from_millis(500)) {
                Ok(snapshot) => {
                    if snapshot.timers.len() == 800 {
                        final_snapshot = Some(snapshot);
                        break;
                    }
                }
                Err(_) => {
                    handle.send(DaemonCommand::RequestSnapshot);
                }
            }
        }
        let snapshot = final_snapshot.expect("daemon must publish all 800 timers");
        assert_eq!(snapshot.timers.len(), 800);
        assert!(snapshot.stopwatch.running());
        drop(handle);
    }

    #[test]
    fn daemon_shuts_down_cleanly() {
        let ctx = egui::Context::default();
        let visible = Arc::new(AtomicBool::new(false));
        let (handle, _updates) = DaemonHandle::spawn(ctx, visible, &offline_config());
        let started = Instant::now();
        drop(handle);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "shutdown must be prompt"
        );
    }

    #[test]
    fn hidden_daemon_does_not_publish() {
        let ctx = egui::Context::default();
        let visible = Arc::new(AtomicBool::new(false));
        let (handle, updates) = DaemonHandle::spawn(ctx, visible, &offline_config());
        handle.send(DaemonCommand::TimerAdd {
            name: "hidden".into(),
            total: Duration::from_secs(3600),
            looping: false,
            sound: None,
            start: true,
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            updates.try_recv().is_err(),
            "hidden UI must not receive snapshots"
        );
        drop(handle);
    }
}
