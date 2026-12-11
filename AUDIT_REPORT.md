# Efficient Timer - Adversarial Audit & Remediation Report

Target: `v0.1.0-alpha.3` -> remediation for `v0.1.0-alpha.4`
Method: four independent adversarial critic sub-agents inspected the full repository with
zero sugarcoating. No local compilation was performed (see `AGENTS.md`); every code claim was
verified against the checked-in sources and the vendored crate sources, and every fix is
verified by GitHub Actions CI (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test`, and the three release builds).

## Summary

| Area | Findings | Headline verdicts |
|---|---:|---|
| 1. Daemon, close-to-tray & alert delivery | 36 (0 CRITICAL, 7 MAJOR) | Daemon independence PASS: timers, alarms, audio, notifications and NTP run on their own threads, not in `App::update()`. Gaps: no single-instance lock, sleep/wake grace window unreachable, tray snooze no-op while hidden, UI-thread blocking send, late NTP double-apply. |
| 2. SNTP math, display precision & RAM | 19 | SNTP byte layout, epoch delta, fraction conversion, signed offset and RTT formulas are correct; `+250 ms` is genuine local clock error, not a bug. Real issues: working-set-only RAM reporting, millisecond clipping in fixed columns, precision ignored in several screens, snapshot queue holding deep clones. |
| 3. UI & ergonomics | 30 (1 CRITICAL, 9 MAJOR) | Table rows overflow their ListView by the inter-cell spacing (last control clipped), solid black scrollbar handle, selected tab paints over the first group-box title, duration input clips `00:15:00`, Settings overflows at every window size, missing "Start Minimized to Tray". |
| 4. Automated proof & headless geometry | 11 | No UI geometry test exists at all; a headless `egui` probe harness is feasible with `RawInput.screen_rect` + `Context::run_ui`; `CommandSink` seam required to drive tabs without `eframe::CreationContext`. |

Counts: 0 CRITICAL daemon failures, 1 CRITICAL UI defect (table row overflow), ~17 MAJOR, and
~96 findings in total across the four audits.

## Key honest verdicts from Phase 1

- **Background daemon:** timers, alarms, audio playback and OS notifications are evaluated by
  the `timing-daemon` thread and its worker threads, completely independently of the GUI event
  loop. Hiding the window to the tray does not pause them.
- **What cannot happen:** this is a portable user-space binary, not a Windows Service. If the
  process is killed in Task Manager, if Windows shuts down, or if the session ends, in-memory
  timers stop and pending alarms do not ring. Timers are session state (only alarms, settings
  and pinned cities persist). There is no wake-from-sleep alarm, no re-add after Explorer
  restarts, and no background start without a logged-in session.
- **NTP `+250 ms`:** the codec and offset math were verified byte-by-byte; the residual error
  budget is sub-millisecond. `+250 ms` is genuine local clock error of an unsynchronized
  machine (a normal 20 ppm RTC drifts ~1.7 s/day), and the measured offset is only accurate to
  about ±RTT/2. The app now displays both offset and RTT.
- **RAM:** the `99.6 MB` figure was the working set, which includes shared GPU/OpenGL DLLs.
  Private memory is reported separately now, and the snapshot queue was shrunk from 64 to 4
  entries to cut retained copies.

## Remediation status (Before -> After)

All findings were triaged and the actionable ones fixed for `v0.1.0-alpha.4`. Verified by CI:
`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, the full test suite (including
the new headless geometry suite) and all three release builds.

### UI, layout and ergonomics

| Before | After |
|---|---|
| Table rows overflowed their ListView by the 4px inter-cell spacing; the World Clock delete button was ~90% clipped (CRITICAL). | `table_row` lays out with zero inter-cell spacing and cells carry their own padding. Columns resolve proportionally to the exact well width. The geometry suite asserts cell text always fits. |
| Solid black 14px bar down the right of every table (scrollbar handle painted with black `fg_stroke`). | ListViews use `ScrollBarVisibility::AlwaysHidden` (wheel scrolling) and `scroll.foreground_color = false`; the 14px reserve is gone and headers span the full well width. |
| Selected tab painted over the "Create Timer" group-box title by ~6px. | 10px clearance between the tab strip and the raised body; the geometry suite asserts zero tab/group-box intersection. |
| `00:15:0` clipped in the 62px duration input; `07:00` at the edge of the 46px alarm input. | All text inputs go through `widgets::input`, which sizes the field from the measured galley (+26px). The geometry suite asserts every input is at least its text + 18px wide. |
| Settings overflowed at every window size, the millisecond banner clipped the "Enable Auto NTP" button, About duplicated Help > About. | Settings regrouped into Display (with live preview and a stacked, wrapped drift banner), NTP (mode/interval/server/validation plus a sunken status panel with LED, offset, RTT, last sync, error), Alerts (Test Chime + Test Notification) and Window. About removed. Cleanly scrollable, width-safe rows. |
| Alert banners grew the top chrome without bound. | At most 2 banners render, with a "+N more" summary and Dismiss All. |
| No "Start Minimized to Tray" option. | `config.start_minimized` + Settings checkbox; the app hides on the first frame (only if a tray exists). |
| Fixed-width columns clipped millisecond values (`Snooze 07:00`, lap splits). | Columns widened to the measured worst case and covered by the cell-fit assertion. |
| No UI test existed at all. | New headless geometry suite renders every tab at 480x440, 520x480 and 680x560 through the real UI functions and asserts: no tab/group-box overlap, no same-row leaf overlap, every input fits its text, the status bar is inside and pinned to the screen, and every header spans its table well. |

### Daemon, tray and alert delivery

| Before | After |
|---|---|
| Two launches meant two daemons, double alarms/audio/toasts and two processes writing the same config temp file. | Single-instance lock via `std::fs::File::try_lock` (released by the OS on process death). A second launch restores and focuses the running window on Windows and exits quietly elsewhere. Config temp files are unique per process. |
| Re-opening from the tray did not restore a minimized window. | Show sends `Minimized(false)` + `Visible(true)` + `Focus` and requests a fresh snapshot. |
| Tray "Snooze 5 min" was a no-op while hidden (stale UI snapshot). | `DaemonCommand::AlertSnoozeLatest` is resolved inside the daemon, which owns the live alert queue. |
| A forward clock jump / sleep recomputed alarm schedules before checking them, so a late alarm could never ring inside the 90s grace and "Missed" was never logged. | Forward jumps leave schedules to `check_due` (ring within grace, otherwise Missed + reschedule); backward jumps recompute. One-shot alarms missed during sleep are disabled instead of rescheduled +24h, and snooze expiry respects the grace window. Semi-automatic mode also resyncs after wake. |
| An NTP query that never produced a result left the clock in `SYNCING` forever; a zero wait busy-spun while a query was in flight; late duplicate results were applied twice. | 10s in-flight timeout guard, in-flight-aware `next_wait` (never zero), and results are ignored when no query is in flight. The startup `Syncing` latch was removed. NTP is never queried in Off mode, and late results after switching Off are discarded. |
| Failed snapshot publishes were treated as delivered (clearing `dirty`), and alert-raising ticks did not mark the snapshot dirty. | `publish` reports success; `dirty` is retained for a retry (with a 100ms retry cadence), and any engine effect marks the snapshot dirty. Snapshot queue reduced from 64 to 4 to cut retained deep clones. |
| `DaemonHandle::send` could block the UI thread indefinitely on a full queue. | `send_timeout(1s)` with a logged drop; the daemon is never blocked by its own queue. |
| Hidden alerts relied only on a toast that Focus Assist can suppress. | Alerts also send `ViewportCommand::RequestUserAttention` (taskbar flash) when the window is hidden. |
| A dead audio stream could wedge later alerts; the loop had a 250ms silent gap. | A fresh `Player` is created per alert from the shared device; the loop polls every 100ms; stopping drops the player. |
| RAM showed only the working set (includes shared GPU/OpenGL DLLs). | `PROCESS_MEMORY_COUNTERS_EX` private bytes are the displayed figure; the working set is in the tooltip. Linux reports `RssAnon`/`VmRSS`. |

### SNTP and precision

| Before | After |
|---|---|
| Suspicious `+250 ms` offset. | Byte-by-byte audit found no math bug: layout, epoch delta, fraction conversion, signed offset, RTT and validation are correct, with sub-millisecond error budget. `+250 ms` is genuine local clock error (an unsynced RTC drifts ~1.7s/day); the measurement is only accurate to about ±RTT/2. Offset and RTT are now both displayed (header tooltip, status bar, Settings status panel). |
| Precision applied only to the header clock and world rows. | UTC line, world preview, timer seconds and end time all follow the precision setting; millisecond values are covered by the fit assertions. |
| NTP era resolution depended on the current time in tests. | `ntp_seconds_to_unix_at` takes the reference time; bit-exact request/response vectors and deterministic era tests added. |

### Known remaining items

- DNS resolution in the NTP worker cannot be given a timeout with `std`; the daemon's 10s in-flight guard bounds the visible impact.
- A very late reply from an older query can still be applied to a newer in-flight query (the command shape carries no generation id).
- notify-rust on Windows uses the PowerShell AUMID (verified in the dependency source), so toasts are attributed to PowerShell; the in-app banner and taskbar flash are the reliable fallbacks.
- The NTP offset is not aged out over time; it stays applied until the next sync or a detected clock jump.
- The geometry suite asserts layout invariants, not appearance: pixel colors and the feel of the bevels still need a human look at the built artifact.

## Capabilities & Honest Limitations

What works while the window is hidden in the tray:
- countdown timers (monotonic `Instant`), looping timers, alarms (wall clock, DST-aware),
- alert audio (looping chime until Dismiss/Snooze), desktop notifications and taskbar flash,
- NTP polling, clock correction and sleep/wake resync,
- the tray menu itself (Open/Hide, Quick Timer, Dismiss, Snooze, Quit).

What cannot happen - this is a portable user-space binary, not a Windows Service:
- If the process is killed (Task Manager) or Windows shuts down / the session ends, in-memory
  timers and pending alarms are gone. Timers are session state; only alarms, settings and pinned
  cities persist.
- There are no wake timers: an alarm cannot wake a sleeping machine.
- There is no background start without a logged-in desktop session, and the tray icon is not
  re-added automatically if Explorer restarts.
- Toast delivery depends on Windows notification settings (Focus Assist can suppress it); the
  in-app alert banner and taskbar flash are the fallback.
- NTP accuracy is bounded by network round-trip time (about ±RTT/2); the displayed offset is the
  applied correction, not a guarantee of absolute accuracy.
- On Linux the tray needs a StatusNotifierItem host; without one the app still runs with its
  window.

---

# Appendix A - Audit 1: Daemon, close-to-tray & alert delivery (Critic #1)
# Audit 1 - Daemon, Tray, Audio, Notifications (Systems Level)

Static review only: no cargo/rustc compilation was run. Dependency sources were read from the
installed registry (`eframe 0.38.0`, `egui-winit 0.38.0`, `winit 0.30.13`, `notify-rust 4.19.0`,
`tauri-winrt-notification 0.8.1`, `rodio 0.23.0`). The std lock API was verified against the
published docs (installed toolchain is Rust 1.99.0; `rust-src` is not installed).

---

## Finding 1: [Q1] Close-to-tray hide and reopen from the tray are wired correctly end-to-end

Severity: OK

Evidence: `src/app.rs:233-241` cancels the close and hides, `src/app.rs:108-123` toggles
visibility:

```rust
if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    self.hide_window(ctx);
}
...
fn hide_window(&mut self, ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
...
fn show_window(&mut self, ctx: &egui::Context) {
    if self.hidden {
        self.hidden = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
```

`src/tray.rs:85-132` maps the "Open / Hide" menu item to `TrayAction::ShowHide`, and
`src/app.rs:125-128` toggles. eframe 0.38 keeps running `logic()` for hidden windows
(`eframe-0.38.0/src/native/glow_integration.rs:717-748`, `run_logic`), and processes viewport
commands for invisible windows (`eframe-0.38.0/src/native/run.rs:248-255`), so `Visible(true)` and
`Focus` are applied while hidden. `egui-winit-0.38.0/src/lib.rs:2033` maps Visible to
`window.set_visible`, `:2126-2130` maps Focus to `focus_window()`. The tray handler calls
`ctx.request_repaint()` (`src/tray.rs:130`), which is what wakes the hidden-window logic pass.

Fix: none required for the core cycle. (See Findings 2, 3, 6 for edge cases.)

---

## Finding 2: [Q1] "Open / Hide" from the tray does not restore a minimized window

Severity: MINOR

Evidence: `src/app.rs:114-123` only sends `Visible(true)`/`Focus` when `self.hidden` is true.
A minimized (not hidden) window takes the `hide_window` branch on the first click
(`src/app.rs:100-106`). On reopening, winit uses `SW_SHOWNOACTIVATE`/`SW_SHOW`
(`winit-0.30.13/src/platform_impl/windows/window_state.rs:327-336`), which does not restore a
minimized window, and `focus_window()` explicitly does nothing when minimized
(`winit-0.30.13/src/platform_impl/windows/window.rs:1016-1026`):

```rust
let is_visible = window_flags.contains(WindowFlags::VISIBLE);
let is_minimized = util::is_minimized(self.hwnd());
...
if is_visible && !is_minimized && !is_foreground {
```

The same issue affects `TrayAction::QuickTimer` (`src/app.rs:128-137`): it calls `show_window`,
which is a no-op when the window is merely minimized, so the tray click starts a timer but shows
nothing.

Fix: in `show_window` (and for explicit tray Show/QuickTimer actions), always send
`ViewportCommand::Minimized(false)` before `Visible(true)` and `Focus`, and drop the
`if self.hidden` guard for explicit show requests. `Minimized(false)` maps to `SW_RESTORE`
(`winit .../window_state.rs:372-378`), after which `focus_window()` is allowed to run.

---

## Finding 3: [Q1] The window can be hidden when no tray icon actually exists, stranding the app

Severity: MAJOR

Evidence: `src/tray.rs:51-57` always returns a `TrayHandle`, but `native::spawn` returns `None`
when the tray icon cannot be created (`src/tray.rs:111-115`: `could not create the tray icon` ->
`return None`). `TrayHandle` exposes no availability query (`src/tray.rs:26-30`), and
`src/app.rs:238-241` hides unconditionally on close. On Linux, `spawn_tray` returns before the
ksni thread knows whether the tray service is available (`src/tray.rs:201-220`), so a failed
StatusNotifierItem host is equally invisible to the app. Result: [X] hides the window with no way
to bring it back except Task Manager.

Fix: add `TrayHandle::is_available(&self) -> bool` (Windows/macOS: `self._tray.is_some()`; Linux:
report readiness through a `crossbeam_channel` from the ksni thread when `tray.spawn()` returns).
In `logic()`, only hide when `self.tray.as_ref().is_some_and(TrayHandle::is_available)`;
otherwise treat the close as a real quit (or show a one-time warning banner and keep the window
visible). Additionally, keep the window in the taskbar (`ViewportCommand::Taskbar`/Minimized)
when no tray exists.

---

## Finding 4: [Q1] Tray "Snooze 5 min" silently does nothing while the window is hidden or minimized

Severity: MAJOR

Evidence: the daemon only publishes snapshots while visible
(`src/daemon/mod.rs:149-156`):

```rust
let visible = ui_visible.load(Ordering::Relaxed);
if visible && (dirty || now.duration_since(last_snapshot) >= Duration::from_secs(1)) {
    publish(&engine, &update_tx, &ctx, now);
```

`App::snapshot` is therefore stale while hidden, and the tray snooze reads it
(`src/app.rs:139-144`):

```rust
TrayAction::SnoozeAlert => {
    if let Some(alert) = self.snapshot.alerts.first() {
        self.daemon.send(DaemonCommand::AlertSnooze(alert.id));
```

An alert that fires while hidden is not in `self.snapshot.alerts`, so the tray snooze is a no-op -
exactly the case where it is needed. (`Dismiss Alert` works because it sends `AlertDismissAll`.)
The same staleness applies when the window is minimized.

Fix: add daemon-side commands that resolve against the engine's own alert list, e.g.
`DaemonCommand::AlertSnoozeLatest` (snooze `self.alerts.first()`) and
`DaemonCommand::AlertDismissLatest`, and have the tray use those instead of snapshot ids. Keep
the snapshot-id commands for the in-window banner.

---

## Finding 5: [Q2] The timing daemon is fully independent of eframe's ui()/logic() - PASS, no GUI frame is needed for timers, alarms, audio or notifications

Severity: OK

Evidence: `DaemonHandle::spawn` starts a dedicated OS thread (`src/daemon/mod.rs:41-61`), and
`run_daemon` owns the whole loop (`src/daemon/mod.rs:143-186`). Every effect is executed on
non-GUI threads in `apply_effects` (`src/daemon/mod.rs:196-231`): audio through the
`audio-worker` thread (`src/audio.rs:64-73`), notifications through a freshly spawned thread
(`src/daemon/mod.rs:207-219`), NTP through the `ntp-worker` thread
(`src/daemon/mod.rs:87-127`, `src/ntp/client.rs:163`). `apply_effects` contains no blocking sends
(`AudioHandle::send` is `try_send`, `ntp.request` is `try_send`, NTP failure is
`cmd_tx.try_send`). The only GUI object touched is `egui::Context::request_repaint`, which is
thread-safe and only used when visible (`src/daemon/mod.rs:190-194`). The daemon's wakeups come
from `engine.next_wait` (running timers, alarm next_fire/snooze, NTP due, 30 s safety re-check;
`src/daemon/engine.rs:507-550`), not from UI frames. Hiding the window cannot stop any trigger.

Fix: none. Do not "simplify" by moving effect processing into `logic()` - this property is what
makes the app work in the tray.

---

## Finding 6: [Q2] Failure to spawn the daemon is silently swallowed

Severity: MINOR

Evidence: `src/daemon/mod.rs:52-59`:

```rust
let join = std::thread::Builder::new()
    .name("timing-daemon".into())
    .spawn(move || { run_daemon(...) })
    .ok();
```

If the thread cannot be created, the app still starts, the UI is fully interactive, and every
`DaemonHandle::send` just logs `timing daemon is not running; command dropped`
(`src/daemon/mod.rs:64-67`) at warn level. The user sees a working-looking clock whose timers
never fire.

Fix: make `spawn` return `Result<(Self, Receiver<Snapshot>), std::io::Error>` and surface a fatal
banner in the UI (reuse `startup_warning`) plus disable timer/alarm controls when the daemon is
absent. At minimum log at error level and set a flag queried by the UI.

---

## Finding 7: [Q2] Death of the daemon thread is never detected by the UI

Severity: MINOR

Evidence: the `JoinHandle` is stored (`src/daemon/mod.rs:36-37`) and only consumed in
`Drop` (`src/daemon/mod.rs:75-83`). In unwind builds (debug, tests), a panic in the daemon leaves
the UI running with frozen snapshots and a ringing sound that can never be stopped, with no
visible error. (`panic = "abort"` in release turns any such panic into process death instead -
see Finding 13.)

Fix: add `DaemonHandle::is_alive(&self) -> bool` using
`self.join.as_ref().is_some_and(|j| !j.is_finished())`, check it in `logic()`, and show a red
"timing daemon stopped" banner (and a tray balloon) when it dies.

---

## Finding 8: [Q3] There is no single-instance protection: launching the .exe twice runs two full daemons

Severity: MAJOR

Evidence: `src/main.rs:13-55` goes straight from config load to `eframe::run_native`; there is no
lock, mutex, socket or pid check anywhere in `src/` (grep for single-instance/lock/mutex returns
only unrelated hits). Consequences with two instances:

- two tray icons and two windows;
- every alarm rings twice (two audio workers, two toasts) and timers are independent per process;
- two NTP clients query the same servers;
- both processes write the same `config.toml`, last writer wins, so edits made in one instance are
  silently discarded by the other;
- both append to the same daily log file.

Fix (concrete design):
1. Lock: in `main()`, before starting eframe, create/open `config_dir/instance.lock` and call
   `File::try_lock()` (stable since Rust 1.89 - see Finding 9). Hold the `File` for the whole
   process lifetime. On `TryLockError::WouldBlock`, this is a second instance.
2. Activate the first instance: write the first instance's PID into the lock file after acquiring
   it, and have the second instance read it and signal "show" over a local IPC channel. Preferred:
   `interprocess` crate (`LocalSocketListener`/`LocalSocketStream` - named pipe on Windows, Unix
   domain socket elsewhere), or platform code (`windows-sys` named pipe / `std::os::unix::net::UnixListener`
   at `$XDG_RUNTIME_DIR/efficient-timer.sock`). Minimal-dependency alternative: a request file
   polled by a small watcher thread in the running instance (4 Hz) that feeds the existing
   `TrayAction` channel. The running instance responds by sending `Visible(true)` + `Minimized(false)`
   + `Focus`.
3. Foreground permission on Windows: the second process is the foreground process, the first is
   not, so `SetForegroundWindow` in the first will be refused. Before signaling, call
   `AllowSetForegroundWindow(first_pid)` (or `ASFW_ANY`) from the second instance; then exit 0.
4. If locking or IPC fails for environmental reasons, log and continue single-instance-less
   rather than refusing to start.

---

## Finding 9: [Q3] `std::fs::File::try_lock` is available on this toolchain and is the correct primitive

Severity: OK

Evidence: installed toolchain is `rustc 1.99.0`. The API (stabilized 1.89.0) documented at
`doc.rust-lang.org/std/fs/struct.File.html`:

```rust
pub fn try_lock(&self) -> Result<(), std::fs::TryLockError>
pub enum TryLockError { Error(std::io::Error), WouldBlock }
```

Platform behavior: `flock(LOCK_EX|LOCK_NB)` on Unix and `LockFileEx` with
`LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY` on Windows; the lock is released when the
handle is closed, including when the process dies, so there is no stale-lock problem. On Windows
the file must be opened with read or write access (`.read(true).write(true)`), not append-only.

Fix (sketch):

```rust
let lock_file = std::fs::OpenOptions::new()
    .read(true).write(true).create(true)
    .open(config_dir.join("instance.lock"))?;
match lock_file.try_lock() {
    Ok(()) => { /* first instance: write pid, keep lock_file alive */ }
    Err(std::fs::TryLockError::WouldBlock) => { /* second instance: signal + exit */ }
    Err(std::fs::TryLockError::Error(err)) => { /* log, continue */ }
}
```

---

## Finding 10: [Q3] Concurrent instances corrupt the shared config temp file

Severity: MAJOR

Evidence: `src/config.rs:270-276`:

```rust
let tmp = path.with_extension("toml.tmp");
{
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
}
std::fs::rename(&tmp, path)
```

Both instances use the identical `config.toml.tmp`. `File::create` truncates while the other
process is writing, so the renamed file can contain interleaved/truncated TOML - a corrupt config
that next launch replaces with defaults (plus a warning). Even with a single instance this is only
safe because the write and rename are serialized in one process.

Fix: use a per-process unique temp name, e.g.
`path.with_extension(format!("toml.{}.tmp", std::process::id()))`, and preferably write the config
from a single owner (the instance lock from Finding 8 guarantees only one writer).

---

## Finding 11: [Q4] Windows toasts are posted under Windows PowerShell's AUMID, not the app's; `appname()` is a no-op on Windows

Severity: MAJOR

Evidence: the daemon sets only `.appname("Efficient Timer")` (`src/daemon/mod.rs:210-215`).
In notify-rust 4.19.0 `appname` is a no-op on Windows (`notify-rust-4.19.0/src/lib.rs:84` table
row `fn appname(...) | ... | windows: (blank)`), and the Windows backend uses `app_id` if set,
otherwise the PowerShell AUMID (`notify-rust-4.19.0/src/windows.rs:76-80`):

```rust
let app_id = notification
    .app_id
    .as_deref()
    .unwrap_or(Toast::POWERSHELL_APP_ID);
let mut toast = Toast::new(app_id)
```

`tauri-winrt-notification-0.8.1/src/lib.rs:323-329` documents `POWERSHELL_APP_ID` as "This can be
used if you do not have an AppUserModelID. However, the toast will erroneously report its origin
as powershell." Practical result: toasts do display (the PowerShell AUMID is registered), but they
are attributed to "Windows PowerShell", show the PowerShell icon, and activation can launch
PowerShell rather than this app. A custom, unregistered AUMID is the opposite failure: for
unpackaged desktop apps Windows requires the AUMID to be registered via a Start Menu shortcut;
otherwise `ToastNotifier.Show` commonly fails or the toast is silently dropped (the exact HRESULT
varies by Windows version).

Fix: either (a) accept the PowerShell fallback and document it, or (b) do it properly: call
`SetCurrentProcessExplicitAppUserModelID("Dp1x.EfficientTimer")` at startup, create a Start Menu
shortcut with that AUMID (first run or installer), and pass it with
`Notification::app_id(...)` (Windows-only builder, `notification.rs:208-212`). Also set the toast
icon via `Notification::image_path` so it does not show the PowerShell logo.

---

## Finding 12: [Q4] Notification failures and Windows suppression are invisible; no OS-level fallback

Severity: MAJOR

Evidence: `src/daemon/mod.rs:207-219`:

```rust
Effect::Notify { title, body } => {
    std::thread::spawn(move || {
        ...
        if let Err(err) = notification.show() {
            debug!("desktop notification unavailable: {err}");
        }
    });
}
```

Failures are logged at `debug` (invisible under the default `info` filter). Worse, `show()`
returning `Ok` does not prove the toast was shown: Windows silently suppresses toasts under Focus
Assist / "Do not disturb" / disabled notifications, and there is no error at all. The in-app
banner only helps if the window is open, and a hidden window has no taskbar button to flash.

Fix: (1) log at `warn` with the full error; (2) in `logic()`/`ui()`, when `snapshot.alerts`
transitions from empty to non-empty, send
`egui::ViewportCommand::RequestUserAttention(UserAttentionType::Critical)` - winit maps this to
`FlashWindowEx(FLASHW_ALL | FLASHW_TIMERNOFG)` on Windows
(`winit-0.30.13/src/platform_impl/windows/window.rs:935-959`) - and send
`RequestUserAttention(Reset)` when all alerts are dismissed; (3) consider notify-rust's
`urgency(Urgency::Critical)` on Windows, which maps to the `Reminder` scenario
(`notify-rust-4.19.0/src/windows.rs:70-75`) and keeps the toast on screen until dismissed; (4) when
hidden, the toast is the only OS indicator - document that.

---

## Finding 13: [Q4] Notification thread has no COM/WinRT initialization, can panic in notify-rust, and the toast handle is dropped

Severity: MINOR

Evidence: `std::thread::spawn` in `src/daemon/mod.rs:209` calls `Notification::new()` and
`show()` with no `CoInitializeEx`/`RoInitialize`, and neither notify-rust nor
tauri-winrt-notification initializes an apartment anywhere (grep: no matches). If WinRT rejects
the uninitialized thread (`CO_E_NOTINITIALIZED`), the error is only logged at debug (Finding 12).
`Notification::new()` itself calls `exe_name()` which unwraps
(`notify-rust-4.19.0/src/notification.rs:25-31`: `std::env::current_exe().unwrap()...`); with
`panic = "abort"` (`Cargo.toml:49-55`) a panic in that thread aborts the whole application. The
returned `NotificationHandle` is dropped immediately, so the `on_activated`/`on_dismissed`
channels are closed and clicking the toast cannot bring the app up.

Fix: in the notification thread call `windows::core::initialize_mta()` (or `CoInitializeEx`)
before showing; wrap the body in `std::panic::catch_unwind` or avoid notify-rust's unwrap path by
constructing the toast through tauri-winrt-notification directly; keep the handle alive (or
explicitly document that activation is unsupported) and, if kept, forward activation into the app
via the same channel used by the tray.

---

## Finding 14: [Q4] One detached thread per alert, with no deduplication

Severity: MINOR

Evidence: `std::thread::spawn` per `Effect::Notify` (`src/daemon/mod.rs:209`). Alerts accumulate
until dismissed (`src/daemon/engine.rs:197-220`), so N simultaneous alerts create N threads and N
toasts. Threads are short-lived (the toast `show()` sleeps 10 ms, `tauri-winrt-notification-0.8.1/src/lib.rs:779-782`),
so this is bounded in practice, but it is unbounded in the number of alerts and each toast is
independent.

Fix: a single notification thread with a bounded command channel and a 1-slot "latest alert"
coalescing policy, so a storm of alerts produces one toast.

---

## Finding 15: [Q5] Audio loops until Dismiss/Snooze, keeps one device stream alive, and degrades gracefully without a device

Severity: OK

Evidence: the engine starts looping audio for every alert (`src/daemon/engine.rs:197-220`
`Effect::PlayAlert { sound, looping: true }`) and stops it only when the alert list empties
(`src/daemon/engine.rs:424-433` dismiss, `:435-459` snooze, `:230-233` source deletion).
`Worker::maybe_loop` re-appends the chime while `looping` (`src/audio.rs:126-137`), polling every
250 ms (`src/audio.rs:147-150`). The cpal stream is owned by `Output` and lives for the whole
worker lifetime (`src/audio.rs:77-82`, `rodio-0.23.0/src/stream.rs:58-63` `_stream: cpal::Stream`),
so alerts do not pay device-open latency after the first one. With no device,
`ensure_output` logs and returns `None` (`src/audio.rs:90-106`), `play` returns, and the rest of
the app continues. The command channel is bounded (32) and `AudioHandle::send` uses `try_send`
(`src/audio.rs:56-61`), so the daemon can never block on audio.

Fix: none for the core behavior (see Findings 16-19 for gaps).

---

## Finding 16: [Q5] The 250 ms poll leaves an audible gap between chime repeats

Severity: MINOR

Evidence: `src/audio.rs:146-150` waits `recv_timeout(Duration::from_millis(250))` while looping,
and only then calls `maybe_loop`, which appends when `player.empty()` (`src/audio.rs:126-137`).
After the chime ends, up to 250 ms of silence passes before the next copy is queued.

Fix: when the queue becomes empty, compute the next repeat from the chime length and sleep
exactly that long (or append the next source when the remaining samples are below one period:
`player.len()`/source duration), or replace the polling loop with an infinitely repeating
`Source` (`rodio::source::repeat_infinite`) and use `player.stop()` to end it.

---

## Finding 17: [Q5] No recovery after the output device is lost or changed

Severity: MINOR

Evidence: `src/audio.rs:90-106` opens the default sink once and keeps it in `self.output`
forever. cpal stream errors only reach rodio's default callback, which logs
(`rodio-0.23.0/src/stream.rs:164-169`); the worker never drops and reopens the device. After a
headset unplug/device switch, alerts stay silent until restart.

Fix: build the sink with a custom error callback that sets an `Arc<AtomicBool>` error flag
(`DeviceSinkBuilder::with_error_callback`, `rodio-0.23.0/src/stream.rs:367-377`), check it in
`ensure_output`/`maybe_loop`, and drop + reopen the `Output` when set.

---

## Finding 18: [Q5] The audio worker can wedge forever via stop()+append() on a dead stream

Severity: MINOR

Evidence: `Worker::play` calls `player.stop()` then `append_sound` (`src/audio.rs:109-118`).
`Player::stop` only sets a flag (`rodio-0.23.0/src/player.rs:301-303`), and `append` blocks in
`sleep_until_end()` while the previous sound drains (`rodio-0.23.0/src/player.rs:104-115`,
`:311-317`). If the cpal callback has died (device removed), the queue is never consumed, `Done`
never signals, and the audio worker blocks forever - after which every audio command is dropped
once the 32-slot queue fills and StopAudio can never run.

Fix: do not reuse one Player across alerts. Store `MixerDeviceSink` and create a fresh
`Player::connect_new(device.mixer())` for each alert, dropping the old Player (its queue
disconnects and the old source ends). This removes the blocking `sleep_until_end` path entirely.

---

## Finding 19: [Q5] Custom sound files are re-decoded from disk on every loop iteration

Severity: MINOR

Evidence: `maybe_loop` -> `append_sound` -> `File::open` + `Decoder::try_from` each time the
queue empties (`src/audio.rs:126-137`, `:176-205`). For a long WAV/MP3 this repeats disk IO and
decoding forever while the alert rings.

Fix: cache the decoded PCM (`Vec<f32>` or a pre-built `SamplesBuffer`) in `Worker` when the sound
is first loaded, and loop the cached buffer.

---

## Finding 20: [Q6] Capability boundary: what still works in the tray vs what cannot survive process death or shutdown

Severity: OK

Evidence: the daemon is a plain user-space thread (`src/daemon/mod.rs:52-59`); there is no Windows
service, no auto-start, no power-management API (grep for
`SetThreadExecutionState|PowerCreateRequest|RegisterServiceCtrlHandler|TaskbarCreated`: no
matches), and timer state is in memory only (`src/daemon/engine.rs:136-149` - `timers: Vec<CountdownTimer>`);
only alarms are persisted, via the config (`src/config.rs:200-229`, `src/app.rs:151-176`).

- Works while hidden/minimized in the tray: countdown timers, looping alarm audio, alarm
  evaluation (wall clock), NTP sync, tray menu, and toasts (subject to Findings 11-12). The daemon
  is a separate OS thread, so winit pausing GUI ticks does not affect it.
- Cannot happen: if the process is killed or crashes, all running timers, ringing alerts and the
  audio loop die with it; nothing is restored on next launch (alarms do come back because they
  live in the config). On Windows shutdown/logoff, winit does not handle `WM_QUERYENDSESSION`
  (no matches in winit 0.30.13), so the process is terminated without a close request - Drop and
  any future `on_exit` do not run, and unsaved config edits are lost. While the machine is
  asleep/hibernated nothing runs (see Finding 24); the app cannot wake the machine (no wake
  timer). If Explorer restarts, the tray icon is not re-added (no `TaskbarCreated` handler).

Fix: document this in the README; implement `App::on_exit` to persist config (Finding 21); if
wake-to-alarm is desired, add a Windows wake timer via `CreateWaitableTimerExW` +
`SetWaitableTimer(..., fResume)` and handle `TaskbarCreated` by re-creating the tray icon (tray-icon
does not do this automatically).

---

## Finding 21: [Q6] Pending config edits are lost on quit or shutdown

Severity: MINOR

Evidence: saving is debounced by 600 ms inside `logic()` (`src/app.rs:268-282`), and
`EfficientTimerApp` implements no `on_exit`
(`eframe-0.38.0/src/epi.rs:237-243` provides the hook). Quitting within 600 ms of a change (or
shutdown, see Finding 20) discards it.

Fix: implement `fn on_exit(&mut self, _gl: Option<&glow::Context>)` (glow feature is enabled) and
call `self.save_config()` there; also save synchronously before handling the Quit tray action.

---

## Finding 22: [Q6] Running timers are not persisted across restarts

Severity: MINOR

Evidence: only `AlarmConfig` entries are serialized (`src/config.rs:200-229`); `CountdownTimer`
state lives solely in the daemon (`src/daemon/engine.rs:136-149`).

Fix: either document this explicitly, or persist timer state (id, name, total, remaining, running,
anchor as wall-clock projection) in the config on change and restore it at startup with a
"resume as paused" policy to avoid stale fires.

---

## Finding 23: [Q7] Sleep/clock-jump detection marks NTP stale and resyncs (Automatic mode)

Severity: OK

Evidence: `JumpDetector` compares monotonic vs wall deltas (`src/clock.rs:187-230`), threshold
2 s (`src/daemon/engine.rs:28`), and `tick` reacts (`src/daemon/engine.rs:234-249`):

```rust
if let Some(info) = self.jump.check(now, wall, JUMP_THRESHOLD) {
    ...
    if self.schedule.mode() != NtpMode::Off {
        self.clock.mark_stale();
        self.schedule.on_wake(now);
    }
```

`mark_stale` keeps the last offset applied (`src/clock.rs:141-147`), `on_wake` schedules an
immediate query in Automatic mode (`src/ntp/sync.rs:104-110`), and the same tick dispatches it
(`src/daemon/engine.rs:308-311`). The 30 s periodic re-check while alarms exist or NTP is on
(`src/daemon/engine.rs:547-549`) guarantees the jump is noticed within 30 s of wake even if the
timeout doesn't fire immediately.

Fix: none for this path (see Finding 24 for the alarm interaction and 26 for Semi-Automatic).

---

## Finding 24: [Q7] The jump handler reschedules alarms before `check_due`, so the 90 s grace window can never fire a late alarm after sleep, and "Missed" is never logged

Severity: MAJOR

Evidence: `src/daemon/engine.rs:241-248`:

```rust
let now_local = self.local_now(wall);
for alarm in &mut self.alarms {
    alarm.compute_next(now_local);
}
```

`compute_next` replaces `next_fire` with the next strictly-future occurrence
(`src/timing/alarm.rs:140-146`, `:49-80`). Then, a few lines later,
`alarm.check_due(now_local, DEFAULT_GRACE)` (`src/daemon/engine.rs:284`) sees `now < next` and
returns `Waiting` (`src/timing/alarm.rs:166-183`). So an alarm that went off during a 2-minute
sleep is silently skipped on wake even though it is inside the 90 s grace window
(`src/timing/alarm.rs:16-17`), and the `AlarmCheck::Missed` warning branch
(`src/daemon/engine.rs:287-289`) is unreachable after a detected sleep. This contradicts the
module's stated design ("a missed alarm older than the grace window is skipped").

Fix: only recompute on backward jumps. In the jump branch, if `info.direction() ==
JumpDirection::Backward`, run `compute_next(now_local)` (a backward clock change can leave
`next_fire` a day too far out); for forward jumps, leave `next_fire` alone and let `check_due`
decide: within grace -> rings, beyond grace -> logs Missed and reschedules. Add a regression test
that ticks across a 60 s jump and expects a fire, plus one across a 2 h jump expecting Missed.

---

## Finding 25: [Q7] No double fire in the same minute

Severity: OK

Evidence: `last_fired_minute` is set on fire and checked before firing
(`src/timing/alarm.rs:178-189`):

```rust
if self.last_fired_minute == Some(scheduled_minute) {
    self.compute_next(now);
    return AlarmCheck::Waiting;
}
self.last_fired_minute = Some(scheduled_minute);
```

`AlarmUpdate` preserves the guard (`src/daemon/engine.rs:398-407`), and the snooze path sets it
too (`src/timing/alarm.rs:154-156`). Tests cover the second tick and a clock-jump reschedule
(`src/timing/alarm.rs:303-311`, `:350-359`).

Fix: none.

---

## Finding 26: [Q7] Semi-Automatic mode does not resync after wake

Severity: MINOR

Evidence: on a jump the clock is marked Stale in every non-Off mode
(`src/daemon/engine.rs:240-242`), but `on_wake` only arms an immediate query for Automatic
(`src/ntp/sync.rs:104-109`):

```rust
pub fn on_wake(&mut self, now: Instant) {
    if self.config.mode == NtpMode::Automatic {
        self.next_due = Some(now);
    }
}
```

In Semi-Automatic mode the stale offset stays applied for up to the user interval (default
30 min).

Fix: set `next_due = Some(now)` on wake in both modes (a wake is an exceptional event, not a
regular poll), or at least in Semi-Automatic cap the wait at a short retry (e.g. 60 s).

---

## Finding 27: [Q7] A one-shot alarm missed during sleep is re-armed for the next day

Severity: MINOR

Evidence: on `AlarmCheck::Missed`, `check_due` reschedules but does not disable
(`src/timing/alarm.rs:175-179`). For a one-shot alarm (`is_one_shot`, all days false), the
"next occurrence" is tomorrow's same time (`src/timing/alarm.rs:62-68` - all-false means every
day), so an alarm the user set for one morning rings 24 h later. Firing, by contrast, disables
one-shots (`src/timing/alarm.rs:186-190`).

Fix: on Missed, if `self.is_one_shot()` set `enabled = false; next_fire = None;` (and surface the
"missed" event to the UI), otherwise reschedule as today.

---

## Finding 28: [Q8] No deadlock in DaemonHandle::drop -> join; queues are bounded and effects never block

Severity: OK

Evidence: `src/daemon/mod.rs:75-83` sends Shutdown then joins. The daemon can only block in
`cmd_rx.recv()`/`recv_timeout()` (`src/daemon/mod.rs:160-168`), which Shutdown always wakes; every
effect sink is non-blocking (`try_send` to audio, NTP; `thread::spawn` for toasts), and snapshot
publishing uses `try_send` (`src/daemon/mod.rs:190-194`). All queues are bounded: commands 256,
snapshots 64, NTP 8, audio 32, tray 16 (`src/daemon/mod.rs:26-31`, `src/audio.rs:68`,
`src/tray.rs:48`). If the daemon thread already exited, the send fails and join returns
immediately. The audio and NTP worker `JoinHandle`s are intentionally detached
(`src/daemon/mod.rs:88-90`, `src/audio.rs:69-73`); they exit when their senders are dropped, or at
process exit.

Fix: none required.

---

## Finding 29: [Q8] DaemonHandle::send blocks the UI thread when the command queue is full

Severity: MINOR

Evidence: `src/daemon/mod.rs:63-67`:

```rust
/// Queue a command. Blocks if the queue is full; never panics.
pub fn send(&self, command: DaemonCommand) {
    if self.tx.send(command).is_err() {
```

Callers run on the UI thread (header buttons, tabs, tray handling in `logic()`). The daemon
drains quickly today, so 256 pending commands are unlikely, but any future slow command (or a
wedged daemon) freezes the entire UI on a click.

Fix: use `send_timeout(Duration::from_millis(20))` (or `try_send`) for UI-originated commands and
surface a "busy" warning on failure; keep the blocking `send` only in `Drop` for Shutdown.

---

## Finding 30: [Q8] Zero-wait busy spin when an NTP query is in flight and wake sets next_due

Severity: MINOR

Evidence: in `run_daemon`, `wait == 0` with no queued command just loops
(`src/daemon/mod.rs:157-169`):

```rust
let command = match wait {
    Some(wait) if wait.is_zero() => cmd_rx.try_recv().ok(),
```

`next_wait` considers `schedule.due_in` (`src/daemon/engine.rs:544-546`), and `due_in` is zero
whenever `next_due <= now` (`src/ntp/sync.rs:77-79`). After a jump, `on_wake` sets
`next_due = Some(now)` even if a query is still in flight (`src/ntp/sync.rs:104-109`), and
`mark_in_flight` normally sets `next_due = None` (`:81-84`) but was called before the wake. While
`ntp_in_flight` is true the engine refuses to start another query
(`src/daemon/engine.rs:308-311`), so the wait stays zero until the result or the 10 s in-flight
timeout (`src/daemon/engine.rs:31`, `:305-315`) - a 100% CPU spin for up to that long.

Fix: in `next_wait`, only consider `schedule.due_in(now)` when `!self.ntp_in_flight`, and add the
in-flight deadline as a candidate:
`ntp_started.map(|s| NTP_IN_FLIGHT_TIMEOUT.saturating_sub(now.saturating_duration_since(s)))`.
As belt-and-braces, floor a zero wait to 1 ms in `run_daemon`.

---

## Finding 31: [Q8] The NTP in-flight timeout is not part of the wait computation (checked up to 30 s late)

Severity: MINOR

Evidence: `next_wait` (`src/daemon/engine.rs:507-549`) never looks at `ntp_started`, so the
timeout branch (`src/daemon/engine.rs:305-315`) only runs on the next tick - which is driven by
the 30 s safety re-check (`:547-549`) or an unrelated command. With a 10 s timeout, the clock can
stay `Syncing` for ~30 s after the query actually died.

Fix: same as Finding 30 - include the in-flight deadline in `next_wait`.

---

## Finding 32: [Q8] A late NTP result arriving after the timeout is applied as a second result

Severity: MINOR

Evidence: the timeout resets `ntp_in_flight`/`ntp_started` and calls `schedule.on_result(false)`
(`src/daemon/engine.rs:305-315`). The NTP worker still delivers the original query's
`DaemonCommand::NtpResult` when it eventually finishes (`src/daemon/mod.rs:101-111`), and
`handle` treats it as current: it applies the offset and calls `on_result(true)`
(`src/daemon/engine.rs:474-498`), clobbering the backoff schedule with a possibly minutes-old
sample.

Fix: stamp each query with a generation counter (`ntp_generation: u64` incremented in
`start_ntp`, carried in `NtpRequest`/`NtpResult`) and ignore results whose generation is no
longer current.

---

## Finding 33: [Q8] DNS resolution in the NTP worker has no timeout

Severity: MINOR

Evidence: `src/ntp/client.rs:163-169` calls `to_socket_addrs()` before the UDP socket timeout is
configured (`:181-182`). A hung resolver blocks the single `ntp-worker` thread indefinitely; subsequent requests fill the 8-slot queue and are rejected (`src/daemon/mod.rs:118-126`), and the late result feeds Finding 32.

Fix: resolve on a helper thread with a timeout (or use a resolver with a deadline), and have the
daemon treat "worker busy too long" as a failure (already partly handled by the in-flight
timeout). Document that `DEFAULT_TIMEOUT` covers only the UDP exchange.

---

## Finding 34: [Q8] A dropped snapshot clears `dirty`, so the UI can miss a state change

Severity: MINOR

Evidence: `publish` ignores `TrySendError::Full` (`src/daemon/mod.rs:190-194`) and the caller
clears `dirty` unconditionally (`src/daemon/mod.rs:157`):

```rust
if visible && (dirty || now.duration_since(last_snapshot) >= Duration::from_secs(1)) {
    publish(&engine, &update_tx, &ctx, now);
    last_snapshot = now;
}
dirty = false;
```

If the 64-slot snapshot queue is full (UI thread busy), the newest snapshot is dropped while
`dirty` is cleared; the UI keeps older state until the next 1 s publish.

Fix: make `publish` return `bool` and clear `dirty` only on success (`Ok` or `Disconnected`);
keep it set on `Full` so the next loop retries.

---

## Finding 35: [Q8] A tick that raises an alert does not mark the snapshot dirty

Severity: MINOR

Evidence: `run_daemon` ignores the return of `engine.tick` for the dirty flag
(`src/daemon/mod.rs:146-157`):

```rust
let effects = engine.tick(now, wall);
apply_effects(effects, &audio, &ntp, &cmd_tx);
...
let visible = ui_visible.load(Ordering::Relaxed);
if visible && (dirty || now.duration_since(last_snapshot) >= Duration::from_secs(1)) {
```

If the tick fires a timer within 1 s of the previous publish, the alert is not sent to the UI
immediately, and `next_wait` may then return `None` (no running timer/alarm/NTP), sending the
daemon to sleep in `recv()` - the alert banner can be delayed until the next command. In
practice the 1 s boundary usually saves it, but the race is real and the audio is already ringing
with no dismiss UI.

Fix: `if !effects.is_empty() { dirty = true; }` before applying effects (or have `tick` return
`(Vec<Effect>, bool changed)`), and publish when `!engine.alerts().is_empty()` at least once.

---

## Finding 36: [Q8] Worker shutdown paths are sound; detached join handles are safe

Severity: OK

Evidence: `AudioHandle` senders are dropped when `run_daemon` returns; the audio worker's
`rx.recv()`/`recv_timeout` then returns `Disconnected` and the thread exits (`src/audio.rs:140-174`).
The NTP worker owns a `Sender<DaemonCommand>` clone, but exits when its request channel closes
(`src/daemon/mod.rs:99-113`); a blocked `result_tx.send` returns an error once the daemon receiver
is dropped. The daemon itself exits on the explicit `Shutdown` command
(`src/daemon/mod.rs:75-83`, `:172-173`). No Shutdown path is lost: the daemon holds a sender to
its own queue, so `recv()` cannot spuriously disconnect, and the only exit routes are Shutdown or
an all-senders-gone state that can only happen after the daemon's own senders are dropped.

Fix: none.

---

# Summary

| Severity | Count | Findings |
|---|---|---|
| CRITICAL | 0 | - |
| MAJOR | 7 | 3, 4, 8, 10, 11, 12, 24 |
| MINOR | 20 | 2, 6, 7, 13, 14, 16, 17, 18, 19, 21, 22, 26, 27, 29, 30, 31, 32, 33, 34, 35 |
| OK | 9 | 1, 5, 9, 15, 20, 23, 25, 28, 36 |

Q2 verdict: PASS - no timer, alarm, audio or notification trigger requires a GUI frame, so this is
not a CRITICAL FAILURE. Q3 verdict: FAIL - no single-instance protection exists today.

# Appendix B - Audit 2: SNTP math, display precision & RAM (Critic #2)

# Audit 2 - SNTP math, display precision, RAM footprint

Scope: `C:\Users\Dhane\dev\clock` (`efficient-timer` 0.1.0-alpha.3). Read-only audit: no source edits, no cargo commands. Dependency sources were read from `C:\Users\Dhane\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\`. Text widths were measured with GDI+ at the exact `FontId` pixel sizes used by the app.

Summary: the SNTP math is correct and `+250 ms` is a real local-clock error, not a code bug. The real defects are in presentation, fixed-width layout (clipping and row overflow), the RAM metric (working set only), and a few alarm/backoff edge cases.

---

## Part 1 - SNTP

## Finding 1: SNTP wire format, epoch math and offset/RTT formulas are correct; +250 ms is genuine clock error
Severity: OK
Evidence:
- Request: `src/ntp/packet.rs:64-69` writes `buf[0] = (4 << 3) | 3` (LI 0, VN 4, mode 3) and the transmit timestamp at bytes 40..48. Correct per RFC 4330.
- `t1` is captured **after** DNS and socket setup: resolve at `src/ntp/client.rs:163-175`, bind/connect/timeouts at 179-182, `let t1 = SystemTime::now()` at `client.rs:184`, send at 185, `let t4 = SystemTime::now()` at `client.rs:193` immediately after `recv`. No DNS/setup time leaks into the offset.
- Validation: mode 4 at `packet.rs:83-85`, version 3/4 at 86-88, leap indicator 3 rejected at 89-91, stratum 0 (kiss-o'-death, reference ID bytes 12..16) at 93-96 and `read_kiss_code` 194-199, all-zero transmit rejected at 98-101. Origin is read from bytes 24..32 at `packet.rs:109`.
- Origin echo check: `client.rs:197-204`, tolerance 1 ms.
- Epoch delta: `packet.rs:12` `2_208_988_800` (25567 days x 86400). Correct.
- Fraction conversions are exactly the requested ones: decode `(fraction as u64 * 1e9) >> 32` at `packet.rs:117`; encode `((nanos as u128) << 32) / 1e9` at `packet.rs:140`.
- Offset/RTT: `packet.rs:168-169`, `offset_ns = ((t2-t1)+(t3-t4))/2`, `rtt_ns = (t4-t1)-(t3-t2)`, all in signed `i128`.
Numeric error budget (why 250 ms cannot come from this code):
- NTP fraction quantum is `2^-32 s = 0.233 ns`; truncating encode+decode is < 1 ns.
- `offset_ns as f64`: at ~1.7e18 ns the f64 ulp is `2^(61-53) = 256 ns`, i.e. <= 0.0003 ms.
- Windows `SystemTime::now` is 100 ns resolution on Win8+ (`GetSystemTimePreciseAsFileTime`); even the legacy 15.6 ms tick would bound the error at ~16 ms.
- The only physical 250 ms source is the local clock itself: an unsynced RTC at 20 ppm drifts 1.7 s/day, and CMOS/VM clocks can be off by seconds. Note also that offset accuracy is only +/- RTT/2 due to path asymmetry, so a large RTT can legitimately leave a 250 ms uncertainty.
- If the user is reading "+250 ms" from the UI, that is the correction being applied (`clock.rs:98-99`), not a residual error. The sign convention is consistent everywhere: server-relative offset documented at `packet.rs:147-148`, added to local time at `clock.rs:98-99`, `engine.rs:184-186` and `app.rs:288-290`.
Fix: none in the math. Show RTT (and thus the uncertainty) next to the offset - see Finding 2.

## Finding 2: Offset/RTT presentation is ambiguous and duplicated across three surfaces
Severity: MINOR
Evidence: `src/ui/header.rs:22-25` (`NTP: Synced (+250 ms)`), tooltip at `header.rs:85-93` (`RTT: {} ms` raw u64), `src/ui/status_bar.rs:23-26` (same string again), `src/ui/tabs/settings.rs:226-230` (`Offset: ... | RTT: ... ms`), sign documentation only in code at `packet.rs:147-148`. `format_offset_ms` (`src/format.rs:80-83`) prints `+0 ms` for zero, and the offset is shown for `Stale` too without saying it is a stale correction.
Problems: the sign meaning is never surfaced to the user; RTT is formatted differently on each surface; no sync age; the same information is repeated in the header and status bar.
Fix: one shared formatter used by all three surfaces, e.g. label `Synced (+250 ms, RTT 12 ms)` and tooltip:
`Server: time.cloudflare.com` / `Local clock was 250 ms behind; correction +250 ms applied` / `Last sync 12:34:56 (2 min ago)` / `RTT 12 ms (+/- 6 ms uncertainty)`.
Render `+0 ms` as `exact` or `<1 ms`, and prefix stale values with `stale`.

## Finding 3: The applied offset never ages out; `last_sync_instant` and `measured_at` are stored but unused
Severity: MINOR
Evidence: `src/clock.rs:62-63` stores `last_sync_instant`, accessor at 89-91, but no caller (only `clock.rs` itself). `measured_at` (`src/ntp/client.rs:130`, set at 214) is never read. `corrected_now` always adds the stored offset (`clock.rs:98-99`), and `has_offset` treats `Stale` as still applied (`clock.rs:40-42`). `Snapshot`/`ClockView` carry only `last_sync_wall` (`src/daemon/snapshot.rs:29-37`). `mark_stale` is reachable only through state changes (`clock.rs:143-148`, `engine.rs:238-248`).
Impact: after a failed sync the old offset is applied indefinitely. A later OS time-service step smaller than the 2 s jump threshold (`engine.rs:27`) is not detected, so the stale NTP offset is applied on top of the adjusted clock (double correction) until the next successful sync. `last_sync_instant` is exactly the data needed to expire it.
Fix: expire the offset by age (e.g. 3x the poll interval or 1 h) - set `offset_ms = 0` and state `Stale`; reset on any wall/monotonic discrepancy (lower the threshold for the offset-reset path while keeping 2 s for alarm rescheduling); expose `last_sync_instant`/age in `ClockView` and show `stale, 42 min old` in the UI.

## Finding 4: `query` accepts a single datagram and never sanity-checks t3 >= t2 or RTT
Severity: MINOR
Evidence: `src/ntp/client.rs:186-193` does one `recv`; `client.rs:206-211` computes and applies. A mismatched/spoofed datagram returns `OriginMismatch` and aborts the whole query instead of being discarded. `compute_adjustment` (`packet.rs:160-174`) accepts `t3 < t2`, which yields a negative RTT (clamped to 0 at 173) and a skewed offset; RTT has no plausibility cap (offset does, `client.rs:207`).
Fix: loop `recv` until the timeout, discarding packets that fail mode/version/origin checks; reject `t3 < t2` and `rtt > ~10 s` as malformed; keep the last valid packet.

## Finding 5: Pre-1970 or far-future local clocks cannot synchronize
Severity: MINOR
Evidence: `packet.rs:133-136` returns `(0, 0)` for any `SystemTime` before `UNIX_EPOCH`, so the request transmit field is zero. Era selection in `ntp_seconds_to_unix` (`packet.rs:208-217`) uses `SystemTime::now()`; with a clock decades off, the server's timestamp can decode into the wrong 136-year era. The origin check then fails (`client.rs:197-204`).
Fix: validate origin by comparing the raw response bytes 24..32 to the request bytes 40..48 (exact, era-free) with the decoded 1 ms check only as fallback; select the era from `t1` rather than `now`. A dead-CMOS clock at 1969 or a clock set to 2040 should still be able to sync.

---

## Part 2 - Display precision

## Finding 6: Precision is applied in only two places; switching does take effect immediately but is not honored everywhere
Severity: MAJOR
Evidence:
- Honored: header main clock `src/ui/header.rs:47`, pinned world-clock rows `src/ui/tabs/world.rs:123`.
- Ignored: UTC line always `HH:MM:SS` (`header.rs:59`); world preview always `HH:MM:SS` (`world.rs:68-73`); timer Remaining toggles only millis and always shows seconds (`timers.rs:144`, `format_duration` at `src/format.rs:54-66`); timer End always `%H:%M` (`timers.rs:157`); status-bar next alarm `%H:%M` (`status_bar.rs:42`); alarm Next `%a %H:%M` / `Snooze %H:%M` (`alarms.rs:153-155`); settings last sync `%H:%M:%S` (`settings.rs:234`); stopwatch always millis (`stopwatch.rs:33`, arguably intentional).
- Immediacy: yes for the places that use it - `settings.rs:50` mutates `config` in place, `app.rs:291` reads it every frame and passes it to header/world/timers; the 600 ms save debounce does not gate rendering.
- Side effect of the mismatch: at `HH:MM` precision a running timer still shows seconds, but `repaint_interval` drops to 1 s (`app.rs:213-227`), so the seconds readout visibly skips.
Fix: define the scope explicitly. Recommended: wall-clock displays (header, UTC line, world rows and preview, alarm next) honor `Precision`; countdown/stopwatch readouts always use `HH:MM:SS[.mmm]` driven by `has_millis()`. Either way, keep the repaint cadence at <= 200 ms whenever any seconds field is visible. Add a test that every precision-dependent call site receives the configured precision.

## Finding 7: Fixed-width cells clip at millisecond precision (measured)
Severity: MAJOR
Evidence (measured with GDI+ at the actual `FontId` sizes; Consolas 11 advance = 6.05 px, Tahoma digits are tabular):
- `src/ui/tabs/world.rs:91` Local Time `Fixed(58.0)`, mono 11 (`widgets.rs:552`): `00:00:00.000` = **72.57 px** > 58. Right-aligned (`widgets.rs:558-563`), so the leading `00:` is clipped.
- `src/ui/tabs/alarms.rs:110` Next `Fixed(66.0)`, mono 11: `Snooze 07:00` = **72.57 px** > 66 (8.6 px clipped).
- `src/ui/tabs/timers.rs:110` Remaining `Fixed(76.0)`: `00:00:00.000` = 72.57 + 2 px margin fits, but `100:00:00.000` = **78.62 px** > 76 - hours are unbounded (`format.rs:55-66`).
- `src/ui/tabs/timers.rs:66` duration input `desired_width(62.0)`, Consolas 12: `00:05:00` = 52.78 px + TextEdit margin (~8) fits; `00:05:00.0` = 65.97 + 8 does not - a millisecond duration cannot be displayed while typing.
- `widgets.rs:501-510` header `Finish` = 27.94 px in a 26 px column (clipped).
- Not clipping but shifting: header clock is 75.66 / 118.22 / **176.01 px** for HH:MM / HH:MM:SS / millis (Tahoma 26 bold), so precision changes move the date/UTC block.
Fix: size columns for the worst-case string: world Local Time 78, alarm Next 76, timer Remaining 82, duration input 84; or clamp precision per widget (world clocks to seconds) and show the full value in a tooltip. For numeric cells prefer left-aligned overflow or an ellipsis over right-aligned left-clipping. Add a headless egui test per column: lay out the worst-case string with the real `FontId` and assert `galley.width + margins <= column.width`.

## Finding 8: Table rows overflow the scroll viewport because column widths ignore item spacing
Severity: MAJOR
Evidence: `resolve_columns` (`src/ui/widgets.rs:43-70`) distributes exactly `available` width across columns, but `table_row` (`widgets.rs:522-536`) lays widgets out left-to-right with the global `item_spacing.x = 4.0` (`theme.rs:130`), and rows emit more widgets than there are columns. Cells allocate exact widths (`widgets.rs:543-563`), but the gaps are extra.
Computed with `available = table inner width - 14 px scrollbar` (the scrollbar is forced always-visible, so it consumes 14 px):
- world row (`world.rs:115-175`): 6 widgets, 5 gaps = 20 px, icon is 20 px vs a 22 px column -> row = viewport + **18 px**; the 20 px Delete icon is essentially fully clipped.
- alarms row (`alarms.rs:131-164`): checkbox 17 vs 22, icon 20 vs 22 -> **+13 px**.
- timers row (`timers.rs:134-202`): 8 widgets, 7 gaps = 28 px, shortfalls 22 px -> **+6 px**.
- stopwatch lap row (`stopwatch.rs:108-153`): 4 widgets, 3 gaps -> **+6 px**, so the Delta column is clipped.
The header (`widgets.rs:494-519`) has no gaps, so headers and rows also drift apart progressively.
Fix: make the row layout authoritative - set `ui.spacing_mut().item_spacing.x = 0.0` inside `table_row` and allocate each column as one exact-width cell (wrap the toggle/progress/icon group in a fixed-width cell with its own internal 4 px spacing); or subtract `(widget_count - 1) * spacing` in `resolve_columns`. Add a debug assertion that the summed child rects equal the row rect, plus a regression test.

## Finding 9: No digit jitter on Windows, but the header clock is proportional and Linux falls back to a proportional bold chain
Severity: MINOR
Evidence: measured Tahoma 26 bold `0`, `1`, `8` are all **16.55 px** (tabular), so the Windows header clock does not jitter. The header uses `bold_font(26.0)` (`header.rs:48`), not the mono family. On Linux `tahoma-bold` is absent and the bold family is `proportional + embedded` (`theme.rs:105-116`), i.e. egui's Ubuntu-Light, whose digits are not guaranteed tabular. `Finish` header clipping is in Finding 7.
Fix: render ticking digits with the monospace family, or reserve a fixed-width rect sized for the widest precision and anchor the date/UTC block to it.

---

## Part 3 - RAM footprint

## Finding 10: `mem.rs` reports shared-inclusive working set, not private memory
Severity: MAJOR
Evidence: `src/mem.rs:3-4` documents the metric; struct at 18-29; Windows returns `working_set_size` at 43-48; Linux returns `VmRSS` at 56-60. Working set includes shared OpenGL/D3D driver, font and CRT pages, which is why the number reads 99.6 MB.
Verified layout (`windows-sys-0.61.2/src/Windows/Win32/System/ProcessStatus/mod.rs:117-129`): `PROCESS_MEMORY_COUNTERS_EX { cb: u32, PageFaultCount: u32, PeakWorkingSetSize: usize, WorkingSetSize: usize, QuotaPeakPagedPoolUsage: usize, QuotaPagedPoolUsage: usize, QuotaPeakNonPagedPoolUsage: usize, QuotaNonPagedPoolUsage: usize, PagefileUsage: usize, PeakPagefileUsage: usize, PrivateUsage: usize }` - 80 bytes on x64 (44 on x86). `EX2` (lines 132-145) adds `PrivateWorkingSetSize` and `SharedCommitUsage`.
Design:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryReport {
    /// Resident pages, including shared DLL/driver pages.
    pub working_set: u64,
    /// Private committed bytes (excludes pages shared with other processes).
    pub private: u64,
}
pub fn process_memory() -> Option<MemoryReport> { imp::process_memory() }
```
Windows: add `private_usage: usize` as the last field of the existing `#[repr(C)]` struct (it is already `usize`-aligned, so the layout is field-for-field identical to the SDK struct), set `counters.cb = size_of::<ProcessMemoryCountersEx>() as u32`, keep the same `K32GetProcessMemoryInfo` declaration with the EX pointer type, and return `MemoryReport { working_set: counters.working_set_size as u64, private: counters.private_usage as u64 }`. Optionally try `EX2` first for true private working set, falling back to EX on failure.
Linux: keep `VmRSS` as working set and add `RssAnon` (kernel >= 4.5) as private anonymous; if available, prefer `Pss` from `/proc/self/smaps_rollup` for a shared-aware figure. Fall back `private = working_set` when `RssAnon` is missing.
Display: keep the pane narrow - headline `RAM: {private}` and hover `Private {private} · Working set {working_set} (includes shared GL/D3D pages)`. Putting both numbers inline is risky: the status bar already needs roughly 444 of the 480 px minimum width.
Caveat: `PrivateUsage` is private **commit**, not private resident; label it `Private` in the tooltip rather than claiming it is all RAM.

## Finding 11: `UPDATE_QUEUE = 64` retains up to 64 deep clones of the whole snapshot
Severity: MAJOR
Evidence: `src/daemon/mod.rs:29` and 47; `publish` at `mod.rs:190-194` sends `engine.snapshot(now)` (full clone of timers/alarms/laps/strings at `engine.rs:552-613`, laps at 597). Each `TimerView` is ~100 B plus name and sound-path heap; 800 timers (the stress test scenario, `daemon/mod.rs:247-295`) is ~80 KB+ per snapshot, so the queue can hold several MB. A `Lap` is ~40 B (u32 + two Durations) and laps are unbounded, so 10k laps x 64 queued snapshots is ~25 MB. `try_send` on a full queue drops the **newest** snapshot, so the UI can also render a snapshot up to 64 publishes old.
Fix: set `UPDATE_QUEUE` to 2-4, or replace the channel with a latest-value slot (`Arc<Mutex<Option<Snapshot>>>` or a triple buffer) plus `ctx.request_repaint()`; publish only when dirty, with a 5 s heartbeat instead of the current unconditional 1 Hz (`daemon/mod.rs:150-154`).

## Finding 12: Unbounded lap/alert/timer collections; the alarm mirror allocates every frame
Severity: MINOR
Evidence: `src/timing/stopwatch.rs:23` and 88 - laps grow forever and only `reset` clears them. `engine.rs:135-139` - timers/alarms/alerts are unbounded `Vec`s; `snapshot.rs:22` clones alerts. `app.rs:152-175` `sync_alarms_to_config` rebuilds a `Vec<AlarmConfig>` and clones every label/sound `String` on every `logic()` pass, even when nothing changed and while hidden.
Fix: cap laps (e.g. 10k with a UI notice) or export-and-clear; coalesce alerts per source or cap the queue; rebuild the alarm mirror only when `snapshot.generated_at` changes, or compare fields without allocating.

## Finding 13: Font memory - 3 system fonts plus the embedded defaults are all retained
Severity: MINOR
Evidence: `src/ui/theme.rs:74-121` loads Tahoma, Tahoma Bold and Consolas from disk. Measured sizes: 919,260 + 849,284 + 453,088 = **2.22 MB** kept for the process lifetime, plus `FontDefinitions::default()` embedded fonts still in the fallback chains (Ubuntu-Light 361,676 + Hack 309,408 + NotoEmoji 418,804 + emoji-icon 324,132 = **1.41 MB**). Glyph atlas: `epaint-0.38.0/src/text/glyph_atlas.rs:221-222` (2048 px wide, height doubles) and 381-384 (clears above 80% fill) - bounded, not a leak, but it can reach several MB. There are ~11 distinct (family, size) pairs in use (10/11/12/26).
Fix: when system fonts load, remove unused entries from `font_data` and rebuild the family chains (e.g. `[tahoma, emoji]`, `[consola, emoji]`); consolidate sizes (10/11 -> 10, keep 12 default and 26 for the big clock); keep the emoji font only if labels need it.

## Finding 14: Repaint/hidden discipline is correct for minimized/hidden windows
Severity: OK
Evidence: `app.rs:232-238` sets `ui_visible = !hidden && !minimized`; `repaint_interval` is requested only at the end of `ui()` (`app.rs:446-453`). In eframe 0.38, minimized/hidden windows take the logic-only path (`eframe-0.38.0/src/native/epi_integration.rs:383-395`, `glow_integration.rs:699-701`), so `ui()` - and therefore `request_repaint_after` - is not called while minimized. The daemon sees `ui_visible == false` and stops publishing (`daemon/mod.rs:150-155`), so there is no 60 Hz spin when minimized or hidden to tray.
Remaining caveats (not blockers): `logic()` still samples process memory every 2 s while hidden (`app.rs:252-255`); occlusion is never populated by egui-winit (`egui-winit-0.38.0/src/lib.rs:1475-1532` sets minimized/maximized/fullscreen/focused only), so a fully covered window keeps the 16 ms cadence in millisecond mode. Fix: cap the cadence when `!focused` and no alert is active (e.g. 1 s).

---

## Part 4 - State-machine and test gaps

## Finding 15: A missed one-shot alarm is rescheduled for the next day instead of being disabled
Severity: MINOR
Evidence: `src/timing/alarm.rs:174-178` - on `late > grace` it calls `compute_next(now)` and returns `Missed`. `compute_next` (140-146) uses `next_occurrence` even for all-false repeat days (`alarm.rs:54-80` treats "no days" as every day). `is_one_shot` exists at 135-137 but is not used on the missed path. After a sleep, a one-shot alarm therefore rings 24 h later.
Fix: on `Missed`, if `self.is_one_shot()` then `enabled = false; next_fire = None;` else `compute_next(now)`. Add a test.

## Finding 16: Snooze expiry bypasses the miss grace window
Severity: MINOR
Evidence: `alarm.rs:153-165` - when `now >= snoozed_until`, it always returns `Fired` (and disables one-shots), regardless of how late it is. The normal path skips alarms more than 90 s late (`alarm.rs:174-178`, `DEFAULT_GRACE` at 17). A snoozed alarm that was slept through fires hours late.
Fix: apply the same grace to the snooze branch (return `Missed` and reschedule), or document that snooze deliberately fires late. Add a test.

## Finding 17: Missing alarm edge-case tests
Severity: MINOR
Evidence: existing tests cover the spring-forward gap (`alarm.rs:260-269`), fall-back earliest (`271-279`), weekdays (`243-251`) and midnight (`255-258`). Missing: month/year rollover (Dec 31 23:59 -> Jan 1 00:00), leap day (Feb 29), the second ambiguous occurrence on fall-back day (it can never fire - `next_occurrence` picks the earliest and requires `dt > after`), the exact grace boundary, one-shot `Missed`, snooze across DST, and a 30-minute DST gap zone.
Fix: add those cases using `America/New_York`, `Australia/Lord_Howe` and `Pacific/Apia`.

## Finding 18: NTP backoff can shrink an interval and can panic the daemon on a corrupt config
Severity: MINOR
Evidence: `src/ntp/sync.rs:54-66` derives the base interval from unvalidated u64 config minutes; `sync.rs:96-101` does `saturating_mul(2).clamp(MIN_INTERVAL, MAX_BACKOFF)` then `now + self.current_interval`.
- With a base above `MAX_BACKOFF` (e.g. `semi_interval_minutes = 1440`), one failure shrinks the interval from 24 h to 1 h.
- With a corrupt TOML value near `u64::MAX`, a success sets `current_interval = Duration::from_secs(u64::MAX)` and `Instant + Duration` overflows -> panic in the daemon thread. The UI `DragValue` limits the range (`settings.rs:94-113`) but `config.toml` is untrusted input.
Fix: clamp the base interval to a sane maximum (e.g. 1 day); use `now.checked_add(interval).unwrap_or(now + MAX_BACKOFF)`; clamp backoff with `.min(MAX_BACKOFF.max(base_interval()))`; add a test with `u64::MAX` minutes.

## Finding 19: Off-mode can still arm a query, and late/duplicate NTP results are applied
Severity: MINOR
Evidence: `sync.rs:112-114` `request_now` has no mode check; the test at 210-215 asserts an Off schedule becomes due. The only guard is at the call site (`engine.rs:461-467`). `engine.rs:474-491` accepts any `NtpResult`, applies it and calls `schedule.on_result(..., true)` even when `ntp_in_flight` was already false - reachable after the 10 s in-flight timeout (`engine.rs:306-312`) while the worker is still resolving (DNS can exceed 10 s), or with a duplicate reply. Out-of-order results can overwrite a newer offset.
Fix: make `request_now` refuse in Off mode (or assert in `start_ntp`); tag queries with a generation id and ignore results whose generation is stale; ignore `NtpResult` when no query is in flight. Add tests.

# Appendix C - Audit 3: UI & ergonomics (Critic #3)

# Adversarial UI & Ergonomics Audit - Efficient Timer (Critic #3)

Scope: every screen in `src/app.rs`, `src/ui/header.rs`, `src/ui/quick_bar.rs`, `src/ui/status_bar.rs`, `src/ui/widgets.rs`, `src/ui/theme.rs` and all five `src/ui/tabs/*.rs` files, against a 560x540 default window and the 480x440 minimum (`src/main.rs:28-38`). No source files were modified and no cargo command was run.

Method: Tahoma/Tahoma Bold/Consolas advances were measured with GDI+ `MeasureString` (GenericTypographic) at 96 DPI using the same Windows font files `theme.rs` loads. egui's galley advances differ by roughly +-1-2 px, so findings with margins below 2 px are flagged as borderline; all other conclusions have larger margins. Width chain below is exact from the code, independent of fonts.

## Width budget (used by every finding)

| Stage | @560 | @480 | Source |
|---|---:|---:|---|
| Window (logical points) | 560 | 480 | `main.rs:30-31` |
| Top/bottom panel content (W-2*2 / W-2*3) | 556 / 554 | 476 / 474 | `app.rs:297-299`, `app.rs:347-348` |
| Header group inner (top panel - 2*6) | 544 | 464 | `widgets.rs:448-455` |
| Central panel content (W-6) | 554 | 474 | `app.rs:355-358` |
| Raised body child (central - 3*2) | 548 | 468 | `widgets.rs:437-441` |
| Group box inner (body - 6*2) | 536 | 456 | `widgets.rs:448-455` |
| Table well child (group - 2*2) | 532 | 452 | `widgets.rs:482-490` |
| Table column area (well - 14 scrollbar) | 518 | 438 | `widgets.rs:17`, `timers.rs:108` |

Font reference: Tahoma 12 "00:15:00" = 47.79, Consolas 12 "00:15:00" = 52.78, Consolas 12 "07:00" = 32.99, Tahoma Bold 26 "00:22:29" = 118.22 ("00:22:29.123" = 176.01), Tahoma Bold 12 "Create Timer" = 77.89 (galley height 14.48), Consolas 11 "14:05:09.123" = 72.57, Consolas 11 "2026-12-11" = 60.48, Tahoma 11 "Finish" = 27.94, Tahoma 11 "Local Time" = 52.21, Tahoma 11 "Delta vs Fastest" = 76.96.

## TextEdit inventory (desired width vs text area; identical at 560 and 480 unless noted)

Text area = desired width - 14 px frame margins (7 per side after the 1 px stroke adjustment; 16 px if the plain 8 px button padding applies). Clip is the same at both window widths because every edit except the stretch ones has a fixed desired width.

| Field | Source | Desired | Text area | Content | Clip |
|---|---|---:|---:|---:|---:|
| Timer duration "00:15:00" | `timers.rs:63-67` | 62 | 48 | 52.78 (Consolas 12) | **4.78** |
| Timer name | `timers.rs:61` | 80 | 66 | empty by default | 0 |
| Timer sound path | `timers.rs:86-90` | A-30 (388.78 @480) | 374.78 | hint 219.57 | 0 |
| Alarm time "07:00" | `alarms.rs:44-48` | 46 | 32 | 32.99 (Consolas 12) | **~1** |
| Alarm label | `alarms.rs:50-54` | A-160 (183.9 @480) | 169.9 | user text, clipped by the field | 0 by default |
| Alarm sound path | `alarms.rs:78-83` | A-30 | 374.78 | hint 219.57 | 0 |
| World city search | `world.rs:35-39` | A-48 (358 @480) | 344 | hint 101.87 | 0 |
| Settings custom server | `settings.rs:135-139` | 200 | 186 | hint 166.46 | 0 |
| Quick command | `quick_bar.rs:35-40` | 378.32 @480 / 458.32 @560 | 364.32 / 444.32 | hint 184.73 | 0 |
| Clock header (Label, not TextEdit) | `header.rs:47-51` | auto | n/a | 118.22 @26 bold; 176.01 with millis | 0 @480 (445 total < 464) |

---

## Finding 1: All four ListView tables overflow their columns because `resolve_columns` ignores inter-cell spacing; the last control is clipped (world-clock Delete is 90% invisible)

Severity: CRITICAL

Evidence: `src/ui/widgets.rs:44-70` (`resolve_columns` splits `available` across columns with no allowance for `item_spacing`), `src/ui/widgets.rs:523-536` (`table_row` lays children out left-to-right with the default 4 px spacing), consumed at `src/ui/tabs/world.rs:88-96`, `src/ui/tabs/alarms.rs:105-114`, `src/ui/tabs/timers.rs:107-115`, `src/ui/tabs/stopwatch.rs:84-90`.
Row width = stretch cell + fixed cells + actual widget widths + 4 px x (items-1), while the stretch cell was sized as `available - fixed columns`. At 560/480:
- World: fixed 58+66+44+38+22 = 228; City = 518-228 = 290 (560) / 438-228 = 210 (480). Row = City + 58 + 66 + 44 + 38 + 20 (Delete icon, not the 22 column) + 5*4 = City + 246 = **A+18**. The 20 px Delete icon has only **2 px** inside the ScrollArea clip (A = 518/438) and is effectively unclickable. An invalid-zone row (single 206 px cell) still overflows by 6.
- Alarms: fixed 22+40+56+66+22 = 206; Label = 312/232. Row = 17 (checkbox) + 40 + Label + 56 + 66 + 20 + 5*4 = **A+13**; Delete shows 7 of 20 px.
- Timers: fixed 76+44+26+50+72 = 268; Name = 250/170. Row = Name + 76 + 44 + 20.1 (A/L toggle) + 46 (bar) + 3*20 + 7*4 = **A+6.1**; Delete loses 6 px.
- Stopwatch: fixed 24+74+74 = 172; Delta = 346/266. Row = 24+74+74+Delta+3*4 = **A+12** (no visible text clip because the Delta text is short).

Fix: in `table_row`, set `child.spacing_mut().item_spacing.x = 0.0` and give `cell` 4 px left padding (right-aligned cells already have 2 px). Then the same tables measure A-21.9 (Timers), A-7 (Alarms), A-2 (World), A (Stopwatch) and fit. Alternative: call `resolve_columns(available - 4.0*(columns.len()-1), ...)` in all four tabs. Do not just widen the window: the overflow is invariant with width because the stretch column absorbs the difference.

Recommended column plan with shorter labels (fixed totals chosen so the row widgets fit with >= 4 px slack): Timers = Name Stretch / "Left" 76 / "Ends" 44 / "A/L" 30 / "Bar" 50 / "Act" 72 (fixed 272, Name = 166 @480); Alarms = "On" 22 / "Time" 40 / Label Stretch / "Days" 52 / "Next" 74 / Delete 22 (fixed 210, Label = 228 @480); World = City Stretch / "Time" 76 / "Date" 66 / "UTC" 44 / "Diff" 38 / Delete 22 (fixed 246, City = 192 @480); Stopwatch = "#" 24 / "Split" 74 / "Total" 74 / "Delta" Stretch. If true proportional weights are preferred, use Name/Label/City/Delta = 0.45 of A and distribute the rest by their fixed ratios, but the zero-spacing fix above is what removes the clipping.

## Finding 2: Timer duration input is too narrow for its own default text ("00:15:0")

Severity: MAJOR

Evidence: `src/ui/tabs/timers.rs:63-67` (`desired_width(62.0)`, Monospace 12). TextEdit inner margin is the frame's `button_padding` adjusted for the 1 px stroke: 7 px per side, 14 px total (`theme.rs:131`, egui `text_edit/builder.rs:708-713` + `frame.rs:312-322`). Usable text width = 62-14 = **48 px**; Consolas 12 "00:15:00" = **52.78 px** -> **4.78 px clipped** (using 8+8 margins it would be 46 px vs 52.78 = 6.78 clipped). Seven glyphs occupy 46.2 px, so the user sees "00:15:0" plus a sliver of the last zero.

Fix: `desired_width(72.0)` (52.78+14 = 66.78, leaving 5 px for the caret); 76 if you want a right-side scroll margin. Optionally shrink the preset chips row instead - it has >100 px of slack.

## Finding 3: Alarm time input is at the clipping edge ("07:00")

Severity: MINOR

Evidence: `src/ui/tabs/alarms.rs:43-48` (`desired_width(46.0)`, Monospace 12). Usable width = 46-14 = **32 px**; Consolas 12 "07:00" = **32.99 px** -> **~1 px advance clipped** (3 px with 8+8 margins). The ink of the final zero is narrower than its advance so it may look intact, but there is zero caret room.

Fix: `desired_width(52.0)`.

## Finding 4: Solid black 14 px bar on the right of every table and in Settings

Severity: MAJOR

Evidence: `src/ui/theme.rs:133-138` sets `scroll.floating = false`, `bar_width = 14`, `bar_inner_margin = 0` but leaves `foreground_color = true` (the default of `ScrollStyle::floating`, egui `style/scroll.rs:171-179`); `src/ui/theme.rs:159-168` sets every widget's `fg_stroke` to BLACK; egui paints a solid scrollbar handle from `visuals.fg_stroke.color` when `foreground_color` is true and the track from `extreme_bg_color` (= WHITE, `theme.rs:150`) (`scroll_area.rs:1601-1668`). With a short list the handle length equals the full track, so the whole 14 px x H strip is a solid black rectangle. `src/ui/widgets.rs:17` reserves the same 14 px, `timers.rs:118-121` (and alarms/stopwatch/world) force `AlwaysVisible`, and `widgets.rs:512-517` caps the strip with a raised bevel whose outer right/bottom edge is BLACK. Settings uses the same style with the default `VisibleWhenNeeded` (`settings.rs:29-35`), so it gets a black bar whenever the content overflows (which is always, see Finding 8).

Fix: immediate: `style.spacing.scroll.foreground_color = false;` in `theme::apply` (handle becomes FACE gray instead of black). Preferred: delete `SCROLLBAR_RESERVE` (use 0), switch the four table ScrollAreas to `ScrollBarVisibility::AlwaysHidden`, and, if a visible indicator is required, paint a classic 16 px Win98 scrollbar (dither track, raised handle, arrow buttons) bound to the `ScrollAreaOutput` offset. If the egui bar is kept: `bar_width = 16`, `bar_inner_margin = 1`, `foreground_color = false`.

## Finding 5: The selected tab paints over the first group-box title ("Create Timer")

Severity: MAJOR

Evidence: `src/ui/widgets.rs:357-383` (TAB_HEIGHT = 20, LOWER = 2, selected rect = 22 px tall), `src/app.rs:365-372` (`tab_strip` first, `raised_body` second, `strip.paint_selected` last), `src/ui/widgets.rs:437-441` (body child inset 3 px), `src/ui/widgets.rs:464-468` (title centered on the group-box top border). Arithmetic: title half-height = 14.48/2 = 7.24 px; title top = body_top + 3 - 7.24 = body_top - 4.24; selected tab bottom = body_top + 2 -> **6.24 px of the 14.48 px title is covered** by the opaque FACE fill painted afterwards. This matches the reported tab/Create Timer overlap.

Fix: insert `ui.add_space(10.0)` between `tab_strip` and `raised_body` (>= 8.24 px is required for 2 px clearance; 10 px gives 3.76 px). Keep the paint order; the selected tab must remain on top.

## Finding 6: Group-box titles overlap the previous group's border by 4.24 px

Severity: MINOR

Evidence: `theme.rs:130` (`item_spacing.y = 3`), `widgets.rs:464-468` (title extends 7.24 px above its rect). 7.24-3 = **4.24 px** overlap; the title's FACE mask erases the previous group's bottom groove. Occurs between Create/List groups (`timers.rs:59`+`101`, `alarms.rs:41`+`99`, `world.rs:30`+`84`, `stopwatch.rs:28`+`79`) and between every Settings group (`settings.rs:33-35`).

Fix: `ui.add_space(5.0)` before each `group_box` after the first (3 existing spacing + 5 = 8), or scope `item_spacing.y = 8.0` to the container that holds only group boxes. Do not set it globally inside `raised_body` - it would also inflate every row inside the groups. 8.24 px is the exact threshold.

## Finding 7: Settings millisecond-drift banner overflows; "Enable Auto NTP" is clipped

Severity: MAJOR

Evidence: `src/ui/tabs/settings.rs:52-73`. Banner content width = group inner - 2*5 = 446 @480, 526 @560. Row = LED 9 + 4 + label 409.6 + 4 + button (88.96+16 = 104.96) = **531.56**. Overflow = **85.56 px @480** (button shows ~19 px) and **5.56 px @560**. With the Settings scrollbar visible (Finding 8) subtract another 14 px: 99.56 px @480.

Fix: stack vertically - label with `.wrap()` (409.6 < 433 available, so it fits on one line even at 480) and the "Enable Auto NTP" button on its own row below; or shorten the copy to "ms precision without NTP can drift" plus an inline "Enable NTP" link.

## Finding 8: Settings content is taller than the body - scrollbar always present at 560x540, ~114 px hidden at 480x440

Severity: MAJOR

Evidence: `src/ui/tabs/settings.rs:27-36` (ScrollArea), content built at `settings.rs:33-35`. Estimated from row heights (Tahoma 12 row 14.48, radios 16, buttons 21.48, captions 12.07, group margins 13 top / 6 bottom): Display 73 + NTP 153 + Alerts 40.5 + About 81 + 3*3 gaps = **~357 px**. Body child at 540 = 540 - top chrome (~147: titlebar 20 + menu ~20.5 + header ~89.5 + margins/spacings) - status (~18) - central margins/tab strip/body insets (6+20+6) = **~343 px** -> ~14 px overflow at the default size. At 440 the body child is **~243 px**, so **~114 px** is hidden (~7 radio rows or the entire About group plus a status line). With millisecond precision the banner adds ~23 px. When the bar appears it steals 14 px of width, which makes Finding 7 and Finding 15 worse (reflow feedback loop).

Fix: remove the About group from Settings (it duplicates Help > About and saves 81 px) -> ~276 px, which fits at 540 and needs only ~27 px of scroll at 440. Collapse NTP details or use `CollapsingHeader` for About/Server. Also give the Settings ScrollArea `AlwaysHidden` (wheel scrolling) or a classic 16 px bar (Finding 4) so width does not change when it appears.

## Finding 9: Missing "Start Minimized to Tray" option

Severity: MAJOR

Evidence: `src/config.rs:202-215` has no such field; `src/main.rs:28-38` always shows the window; `src/app.rs:75-89` starts with `hidden: false`. The app already has full tray support (`app.rs:109-149`), so the capability exists but is unreachable.

Fix: add `start_minimized: bool` (serde default false) to `Config`, a checkbox in a new "Window" group in Settings (or under Display), and in `EfficientTimerApp::new` set `hidden = true` + `ViewportCommand::Visible(false)` when enabled. The tray Show/Hide action already restores it.

## Finding 10: Alarm create row overflows by ~6.7 px; "Add Alarm" button is clipped

Severity: MAJOR

Evidence: `src/ui/tabs/alarms.rs:44-61`. After "Time" (26.14) + edit 46 + "Label" (27.96) + spacings, the label edit is sized `available - 160`. Remaining after it = 160 - 4 = 156 px, but the rest needs: "Snooze" 38.06 + 4 + DragValue ("5 min" 29.81 + 16 padding = 45.81) + 4 + "Add Alarm" (54.85+16 = 70.85) = **162.72 px** -> **6.72 px overflow at both 560 and 480** (constant, because the reserve is fixed). The right bevel of "Add Alarm" is cut.

Fix: reserve 175 instead of 160, or move Snooze + Add Alarm to a second row. (A 175 reserve leaves 14.28 px slack.)

## Finding 11: World-clock "Local Time" column clips its header and its millisecond value

Severity: MAJOR

Evidence: `src/ui/tabs/world.rs:89-94` (`Local Time` Fixed 58), header clip at `widgets.rs:506-510` (text starts +4, clip right -3 -> 51 px usable), cell at `world.rs:120-127`. Header "Local Time" = 52.21 -> **1.2 px clipped (borderline)**. At millisecond precision the cell "14:05:09.123" = 72.57 -> **14.57 px clipped**, showing only "14:05:09.1". At HH:MM:SS it is 48.38 and fits.

Fix: widen to 76 px (72.57+2) and shorten the header to "Time"; or display millis as a separate sub-column; the City stretch column can absorb the 18 px.

## Finding 12: Alert banners grow the top chrome without bound, squeezing the workspace

Severity: MAJOR

Evidence: `src/ui/header.rs:99-103` renders every alert; `src/app.rs:294-346` puts the header in the top panel. Each alert row is ~25.5 px plus spacing/space -> ~30.5 px. At the 440 px minimum height, 4 alerts consume ~122 px and the tab body drops below ~130 px; 8 alerts leave no usable workspace.

Fix: cap the visible banners (e.g. first 2) with a "+N more" button that expands, or collapse to one summary banner with the highest-priority alert; alternatively move alerts to a bottom panel or a scrollable strip.

## Finding 13: "Finish" column header is clipped to "Fini(s)"

Severity: MINOR

Evidence: `src/ui/tabs/timers.rs:111-113` (`Finish` Fixed 26), header clip `widgets.rs:506-510`. Usable = 26-4-3 = 19 px; "Finish" = 27.94 -> **8.94 px clipped**.

Fix: keep 26 px and label it "A/L" (~18 px fits the 19 px text inset), or widen to 40 px and rename to "Mode" (29.7 px needs 40 with the 7 px inset). The cell is the Alert/Loop toggle, not a finish time.

## Finding 14: Alarm "Next" cell clips "Snooze 07:00"

Severity: MINOR

Evidence: `src/ui/tabs/alarms.rs:110-114` (`Next` Fixed 66), cell text built at `alarms.rs:151-158` (Consolas 11 "Snooze 07:00" = 72.57) -> **6.57 px clipped**. "Mon 07:00" = 54.43 fits.

Fix: widen to 74 px (the Label stretch column absorbs it) or render "S 07:00" / a snooze icon + time.

## Finding 15: Settings "Alerts" explanatory text is clipped at 480

Severity: MINOR

Evidence: `src/ui/tabs/settings.rs:184-193`. Row = button 103.82 + 4 + icon 20 + 4 + label 382.38 = **514.2 px** vs 456 @480 -> **58.2 px clipped** (72.2 with the scrollbar); it fits @560 by 21.8 px (7.8 with the scrollbar). In a horizontal layout egui uses `TextWrapMode::Extend` (`ui.rs:628-645`), so the label does not wrap.

Fix: put the caption on its own line with `.wrap()`, and add a separate "Test Notification" button next to "Test Chime" (currently the bell icon duplicates the chime action, `settings.rs:186-188`).

## Finding 16: Header alert labels can overlap the Dismiss/Snooze buttons

Severity: MINOR

Evidence: `src/ui/header.rs:113-135`. At 480 the label gets 454 - 13 (LED+gap) - 4 - 74.44 (Snooze) - 4 - 55.77 (Dismiss) = **302.8 px** before the right-to-left group is squeezed. Bold 11 labels wider than ~303 px (about 55 characters) are laid out with Extend and push the buttons left over the text.

Fix: `RichText` label wrapped in `Label::new(...).truncate()` with a hover tooltip, or put the buttons on a second row for long labels.

## Finding 17: Settings NTP section has weak hierarchy and duplicated actions

Severity: MINOR

Evidence: `src/ui/tabs/settings.rs:77-178`. Mode radios carry full descriptions (up to 301 px), interval, server choice, custom endpoint + validation, two identical Sync Now triggers (button + icon, lines 155-168), and a joined muted status string (`settings.rs:172-177`, `218-239`). There is no LED or color for the NTP state in Settings even though `NtpState` has one, and "Sync Now" gives no local in-progress feedback.

Fix: split into "Synchronization" (mode + interval), "Server" (choice + endpoint + validation), and "Status" (sunken pane with LED + a 2-column grid: State / Server / Offset / RTT / Last sync / Last error, error in LED_RED). Keep one Sync Now button; drop the duplicate icon. Use short mode labels with a caption line instead of embedding descriptions in the radio text.

## Finding 18: Titlebar button strip is 2 px too narrow

Severity: MINOR

Evidence: `src/ui/widgets.rs:673-677`: `buttons_rect` width = (right-2) - (right-56) = **54 px**; three 16 px buttons plus two 4 px gaps = **56 px**. In right-to-left order the Minimize button overhangs the intended zone by 2 px.

Fix: use `rect.right() - 60.0`, or set the child `item_spacing.x = 3.0`.

## Finding 19: Native egui controls mixed with the hand-painted Win98 widget set

Severity: MINOR

Evidence: `alarms.rs:56-59` and `settings.rs:92-98,103-107` (DragValue), `world.rs:60-63` (Slider), `timers.rs:84` and `app.rs:481` (checkbox). These use egui's own painting (rounded-ish handles, different focus rings) next to `widgets::button/radio/toggle_button`.

Fix: style them via `ui.spacing_mut()` / widget visuals, wrap them in classic bevels, or replace DragValue with a classic `- [value] +` spin control and the slider with a classic trackbar.

## Finding 20: Quick-command feedback never clears

Severity: MINOR

Evidence: `src/ui/quick_bar.rs:49-56` keeps `state.feedback` until the next submission; the hint line is replaced permanently and there is no timeout.

Fix: clear after ~4 s (store an `Instant`) or on the next `changed()` of the input.

## Finding 21: Header "Sync" button stays enabled while NTP is Off

Severity: MINOR

Evidence: `src/ui/header.rs:64-72` calls `button_enabled(ui, "Sync", true)` and only attaches a tooltip when NTP is off.

Fix: pass `ntp_enabled` as the enabled flag; the tooltip already explains why.

## Finding 22: Header clock row fits at 480 - OK, but only ~19 px of margin in the worst case

Severity: OK

Evidence: `src/ui/header.rs:43-96`. At 480 with millisecond precision: clock 176.01 + 4 + 4 + date/UTC column 78.16 = 262.2; right group = Sync 40.89 + 4 + NTP 120.96 + 4 + LED 9 = 178.85; total ~445 < 464. At 560 there is ~100 px more. At HH:MM:SS the clock is 118.22. No clipping today; a longer NTP error string or a wider date format would start clipping.

Fix: none required; consider `ui.with_layout` truncation on the NTP label for robustness.

## Finding 23: Quick bar input + Run fits at 480

Severity: OK

Evidence: `src/ui/quick_bar.rs:32-48`. Header inner 464; "Quick:" 33.68 + 4 -> input = 426.32-48 = 378.32; Run = 36.83 + 4. Total = **456.83 < 464** (7.2 px slack) at 480, and 536.83 < 544 at 560. The `.max(60.0)` fallback cannot trigger above the 480 px minimum. Hint text 184.73 fits the 362 px text area.

Fix: none.

## Finding 24: Status bar panes fit at 480 - OK, but with no truncation safety net

Severity: OK

Evidence: `src/ui/status_bar.rs:47-82`. With 2 px pane gaps: Daemon 88.84 + NTP 128.96 (+12 ms) + Next Alarm 88.92 + Timers 49.97 + RAM 70.70 + 4*2 = **435.39 < 474** (38.6 px slack); with a 4-digit offset it is 446.39. Panes are content-sized and labels never truncate, so a 6-digit offset or a 4-digit MB figure could still overflow.

Fix: none now; add `Label::truncate()` in `status_pane` for safety.

## Finding 25: Tab strip fits at 480

Severity: OK

Evidence: `src/ui/widgets.rs:357-383`. Widest case (Settings selected, bold 49.73+16 = 66): Timers 52 + Alarms 52 + Stopwatch 72 + World Clock 79 + Settings 66 + 3 px start = **324 < 474**. Six tabs would still fit; a seventh long label would not.

Fix: none.

## Finding 26: Timers create rows fit at 480

Severity: OK

Evidence: `src/ui/tabs/timers.rs:59-98`. Row 1 = 30.70+4+80+4+45.42+4+62+4+77.38+4+36.46 = **351.96 < 456**. Preset row ~233. Sound row = 33.22+4+388.78+4+20 = **450 < 456** (6 px slack - the tightest row; the 30 px reserve is correct).

Fix: none, but the Sound row is the first to break if an icon grows.

## Finding 27: World-clock preview slider row fits at 480

Severity: OK

Evidence: `src/ui/tabs/world.rs:55-76`. "Preview" 41.2 + 4 + slider 218 + 4 + "Reset to Now" 86.91 + 4 + clock 48.38 = **407.49 < 456** at 480; at 560 the slider clamps to 260 -> 449.49 < 536. Slider width is the whole widget (`slider_core.rs:287-294`), so no hidden value box.

Fix: none.

## Finding 28: Settings server/endpoint rows fit

Severity: OK

Evidence: `src/ui/tabs/settings.rs:124-153`. Server row = 33.94+4+100.19+4+55.18+4+93.22 = **294.53 < 456**; endpoint label 46.65 + 4 + 200 = 250.65. Long mode descriptions (301.09 + 17 = 318.09) also fit.

Fix: none.

## Finding 29: Stopwatch readout and lap table

Severity: OK / MINOR

Evidence: `src/ui/tabs/stopwatch.rs:29-75,82-156`. Readout "00:00:00.000" Consolas 26 = 171.54 + "HH:MM:SS.mmm" 75.35 -> fits 456. Lap table row overflows by 12 px like Finding 1, but the Delta text is short so nothing visible clips; header "Delta vs Fastest" 76.96 fits 346/266.

Fix: apply the Finding 1 spacing fix; optionally right-align Split/Total headers over their cells.

## Finding 30: Timers/Alarms/World list group boxes do fill the remaining height

Severity: OK

Evidence: `timers.rs:100-103` (and alarms/world/stopwatch) call `allocate_ui_with_layout(ui.available_size(), ...)`; `table_well` then allocates `ui.available_size()` inside the group frame (`widgets.rs:482-490`). At 540 the body child is ~343 px: create group ~84 + 3 gap -> list group ~256, well ~237 px (header 18 -> ~219 px of rows, ~12 rows); at 440 the well is ~137 px (~6-7 rows). The only vertical defect here is the title overlap (Finding 6), not the fill.

Fix: none for fill.

# Appendix D - Audit 4: Automated proof & headless geometry (Critic #4)

# Audit 4 - Automated CI Proof & Headless UI Geometry

Critic #4, adversarial audit of `efficient-timer` (C:\Users\Dhane\dev\clock).

Constraints honoured: no `cargo` command was run, no source file was edited. Evidence was read
from the repository and from the vendored egui 0.38 sources at
`C:\Users\Dhane\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\egui-0.38.0\`.
Where a claim depends on font metrics it is stated as arithmetic with a stated advance
assumption, not as a measured fact.

The report contains eleven findings (six assigned areas plus five concrete geometry defects the
harness is expected to expose), followed by a file-by-file change list.

---

## Finding 1: Headless egui 0.38 pass - construction is verified; there is no `Context::run` in 0.38

**Severity:** Info (design confirmed, with one API-name correction)

**Evidence:**

`egui::RawInput` in 0.38 has exactly these fields (`egui-0.38.0/src/data/input/raw_input.rs:16-91`):

- `viewport_id: ViewportId`
- `viewports: ViewportIdMap<ViewportInfo>`
- `safe_area_insets: Option<SafeAreaInsets>`
- `screen_rect: Option<Rect>`  <- the screen size lives here
- `max_texture_side: Option<usize>`
- `time: Option<f64>`
- `predicted_dt: f32`
- `events: Vec<Event>`
- `hovered_files: Vec<HoveredFile>`
- `dropped_files: Vec<DroppedFileHandle>`
- `focused: bool`
- `system_theme: Option<Theme>`

There is no `screen_size` field. `RawInput::default()` leaves `screen_rect: None`
(raw_input.rs:95-110), which means "same as last frame" - never acceptable in a test.
`InputState` consumes it as `let viewport_rect = new.screen_rect.unwrap_or(self.viewport_rect);`
(`egui-0.38.0/src/input_state/mod.rs:387`).

`ViewportInfo` is a separate struct (`egui-0.38.0/src/data/input/viewport_info.rs:28-92`) with
`parent`, `title`, `events`, `native_pixels_per_point`, `monitor_size`,
`monitor_refresh_rate`, `inner_rect: Option<Rect>`, `outer_rect: Option<Rect>`,
`minimized`, `maximized`, `fullscreen`, `focused`, `occluded`. `RawInput::viewport()` looks the
active viewport up in `viewports` (raw_input.rs:113-117). `screen_rect` drives panel layout;
`viewport().inner_rect` is what app-level logic reads (`src/app.rs:262`) and
`viewport().maximized` is what the titlebar reads (`src/ui/widgets.rs:666-668`). A harness that
only calls the `show()` functions needs `screen_rect`; a harness that includes the titlebar
should set both.

The 0.38 entry points are `Context::run_ui(&self, RawInput, impl FnMut(&mut Ui)) -> FullOutput`
(`egui-0.38.0/src/context.rs:978-980`) and `Context::run_pass(&self, RawInput, impl FnMut(&Context))`
(context.rs:1011-1013). There is **no** `Context::run` in 0.38 - the task's `run(...)` spelling is
from an older egui. The callback may be invoked more than once per frame: "At most
`Options::max_passes` calls will be issued to `run_ui`" (context.rs:951-955), default
`max_passes = 2` (`egui-0.38.0/src/memory/mod.rs:280-291`).

Fonts do lay out headlessly, confirmed: text layout is CPU-side
(`FontsView::layout_no_wrap`, `epaint-0.38.0/src/text/fonts.rs:460-463`) and the existing test
`theme::tests::apply_and_font_fallback_do_not_panic` (`src/ui/theme.rs:372-379`) already creates a
`Context::default()` and initializes fonts with no GPU or display. The only caveat is where the
fonts come from: `egui`'s own `default` feature is empty (`egui-0.38.0/Cargo.toml:62`), but
`eframe`'s `default_fonts` feature forwards `egui/default_fonts` (`eframe-0.38.0/Cargo.toml:73`)
and this app enables it (`Cargo.toml:11-18`). Feature unification therefore gives the test build
embedded fonts. This must be stated in the test module, because a future split of the UI into a
crate that depends only on `egui` would silently lose all fonts.

**Fix (harness input and frame runner):**

```rust
fn raw_input(size: egui::Vec2, frame: u32) -> egui::RawInput {
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    egui::RawInput {
        screen_rect: Some(rect),
        viewports: std::iter::once((
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                inner_rect: Some(rect),
                outer_rect: Some(rect),
                native_pixels_per_point: Some(1.0),
                focused: Some(true),
                maximized: Some(false),
                minimized: Some(false),
                ..Default::default()
            },
        ))
        .collect(),
        focused: true,
        time: Some(f64::from(frame) / 60.0),
        max_texture_side: Some(8192),
        ..Default::default()
    }
}

/// Run `frames` frames and leave the probe entries of the last pass in place.
fn run_frames(
    ctx: &egui::Context,
    size: egui::Vec2,
    frames: u32,
    mut build: impl FnMut(&mut egui::Ui),
) {
    for frame in 0..frames {
        let output = ctx.run_ui(raw_input(size, frame), |ui| {
            widgets::probe::reset(); // once per pass: multi-pass safe
            build(ui);
        });
        output.drop_without_applying_deltas();
    }
}
```

Use `frames = 2`: the first frame primes `Panel` and `ScrollArea` memory, the second is the
stable geometry that assertions inspect. `FullOutput::drop_without_applying_deltas` exists at
`egui-0.38.0/src/data/output.rs:74-76`.

---

## Finding 2: Thread-local probe and the a-e assertion contract

**Severity:** Info (design), with the note that assertion (a) is incomplete unless group-box title rects are probed

**Evidence:**

No widget currently exposes its rect to a test: every rect in `src/ui/widgets.rs` is a local
(`button_enabled` 89-112, `radio` 117-133, `checkbox` 137-160, `toggle_button` 163-183,
`icon_button` 187-209, `tab_strip` 358-428, `raised_body` 433-443, `group_box` 448-473,
`table_well` 481-492, `list_header` 494-519, `table_row` 522-536, `cell_colored` 543-565,
`led` 568-572, `status_pane` 588-595, `progress_bar` 598-615).

`Rect::intersects` is edge-inclusive in egui 0.38
(`emath-0.38.0/src/rect.rs:250-255`: `self.min.x <= other.max.x && other.min.x <= self.max.x ...`).
Adjacent tabs and adjacent header cells share an edge, so `intersects()` alone would report false
positives for perfectly laid out widgets. Assertions must use the intersection extents, not
`intersects()`.

**Fix (probe API):**

```rust
#[cfg(test)]
pub(crate) mod probe {
    use std::{cell::RefCell, collections::BTreeMap};
    use egui::{Rect, Response, TextStyle, Ui};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub(crate) enum Kind {
        Tab, TabStrip, GroupBox, GroupBoxTitle, RaisedBody,
        Button, ToggleButton, Checkbox, Radio, IconButton, Input,
        Cell, TableWell, TableRow, HeaderRow, HeaderCell, HeaderFiller,
        ProgressBar, Led, StatusPane, StatusBar,
    }

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct Entry {
        pub kind: Kind,
        pub slot: u32,
        pub rect: Rect,
        /// Width of the text that must fit inside (inputs and cells).
        pub content_width: Option<f32>,
    }

    type Key = (Kind, u32);
    type Map = BTreeMap<Key, Entry>;

    thread_local! {
        static ENTRIES: RefCell<Map> = const { RefCell::new(BTreeMap::new()) };
        static NEXT_SLOT: RefCell<BTreeMap<Kind, u32>> = const { RefCell::new(BTreeMap::new()) };
    }

    /// Must be called at the top of every `Context::run_ui` pass.
    pub(crate) fn reset() {
        ENTRIES.with(|entries| entries.borrow_mut().clear());
        NEXT_SLOT.with(|next| next.borrow_mut().clear());
    }

    fn next_slot(kind: Kind) -> u32 {
        NEXT_SLOT.with(|next| {
            let mut next = next.borrow_mut();
            let slot = next.entry(kind).or_insert(0);
            let current = *slot;
            *slot += 1;
            current
        })
    }

    fn insert(entry: Entry) {
        let _previous = ENTRIES.with(|entries| {
            entries.borrow_mut().insert((entry.kind, entry.slot), entry)
        });
    }

    pub(crate) fn record(kind: Kind, rect: Rect) {
        insert(Entry { kind, slot: next_slot(kind), rect, content_width: None });
    }

    pub(crate) fn record_with_content(kind: Kind, rect: Rect, content_width: f32) {
        insert(Entry {
            kind,
            slot: next_slot(kind),
            rect,
            content_width: Some(content_width),
        });
    }

    /// Records an input rect plus the galley width of the text it displays.
    pub(crate) fn record_input(
        ui: &Ui,
        response: &Response,
        text: &str,
        style: TextStyle,
    ) {
        let font = ui
            .style()
            .text_styles
            .get(&style)
            .cloned()
            .unwrap_or_else(|| crate::ui::theme::mono_font(12.0));
        let width = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, crate::ui::theme::BLACK)
            .size()
            .x;
        record_with_content(Kind::Input, response.rect, width);
    }

    pub(crate) fn entries() -> Vec<Entry> {
        ENTRIES.with(|entries| entries.borrow().values().copied().collect())
    }

    pub(crate) fn entries_of(kind: Kind) -> Vec<Entry> {
        entries().into_iter().filter(|entry| entry.kind == kind).collect()
    }
}
```

Why slots and not semantic tags: `reset()` runs once per pass, so a per-`Kind` counter reproduces
the same sequence on every pass and the map always holds exactly one entry per widget. A tag
string or a global counter would either collide or duplicate across the two passes. The widget
order is state-driven, not layout-driven (nothing in these tabs is virtualized), so the sequence
is stable between passes.

Call sites (all statements are `#[cfg(test)]`, so they compile out of release builds):

| File:function | Kinds recorded |
|---|---|
| `src/ui/widgets.rs:button_enabled` | `Button` |
| `src/ui/widgets.rs:toggle_button` | `ToggleButton` |
| `src/ui/widgets.rs:checkbox` | `Checkbox` |
| `src/ui/widgets.rs:radio` | `Radio` |
| `src/ui/widgets.rs:icon_button` | `IconButton` |
| `src/ui/widgets.rs:tab_strip` | `TabStrip`, one `Tab` per label |
| `src/ui/widgets.rs:raised_body` | `RaisedBody` |
| `src/ui/widgets.rs:group_box` | `GroupBox` (frame rect), `GroupBoxTitle` (title mask rect) |
| `src/ui/widgets.rs:table_well` | `TableWell` |
| `src/ui/widgets.rs:table_row` | `TableRow` |
| `src/ui/widgets.rs:list_header` | `HeaderRow`, one `HeaderCell` per column, `HeaderFiller` |
| `src/ui/widgets.rs:cell_colored` | `Cell` + content width |
| `src/ui/widgets.rs:led` | `Led` |
| `src/ui/widgets.rs:status_pane` | `StatusPane` |
| `src/ui/widgets.rs:progress_bar` | `ProgressBar` |
| `src/ui/status_bar.rs:show` | `StatusBar` (the `Frame::show` response rect) |
| `src/ui/quick_bar.rs:show` | `Input` (quick command field) |
| `src/ui/tabs/timers.rs:show` | `Input` x3 (name, duration, sound) |
| `src/ui/tabs/alarms.rs:show` | `Input` x3 (time, label, sound) |
| `src/ui/tabs/world.rs:show` | `Input` (city search) |
| `src/ui/tabs/settings.rs:show` | `Input` (custom NTP endpoint, only in the Custom case) |

Assertion helpers and tolerances (`EPS = 0.5` points; sub-pixel layout noise is far below real
defects, which are several points):

```rust
const EPS: f32 = 0.5;

/// Positive-area overlap. Edge-touching rects have zero width or height and pass.
fn overlaps(a: egui::Rect, b: egui::Rect) -> bool {
    let hit = a.intersect(b);
    hit.width() > EPS && hit.height() > EPS
}

fn same_row(a: egui::Rect, b: egui::Rect) -> bool {
    (a.max.y.min(b.max.y) - a.min.y.max(b.min.y)) > EPS
}
```

- **(a) Tab strip vs group boxes.** For every `Tab` rect and every `GroupBox` rect, and separately
  every `GroupBoxTitle` rect, assert `!overlaps(tab, group)`. Tolerance: 0.5 px. With frame rects
  only this passes today; with title rects it fails (Finding 8).
- **(b) Pairwise leaf intersections.** Leaf kinds are `Button, ToggleButton, Checkbox, Radio,
  IconButton, Input, Cell, HeaderCell, ProgressBar, Led`. For every pair with `same_row(a, b)`,
  assert `!overlaps(a, b)`. This is stronger than "toolbar rows" and still correct: adjacent
  widgets are separated by `item_spacing = 4` and adjacent header cells/tabs only touch.
- **(c) Input anti-clipping.** For every `Input`, `content_width` must be `Some(w)` and
  `rect.width() >= w + 12.0 - EPS`. The text measured is the displayed value, or the hint when the
  value is empty. Cases include the defaults, `duration_input = "00:15:00"`, `time_input =
  "23:59"`, and a `Config` with `NtpServerChoice::Custom`. Note the response rect includes the
  theme's 8 px horizontal padding, so this outer-rect check is the lenient version; the inner text
  rect is `rect.width() - 16 - stroke` and would be stricter.
- **(d) Status bar inside the screen.** `screen = Rect::from_min_size(Pos2::ZERO, size)`.
  Assert `screen.contains_rect(status)` (`emath-0.38.0/src/rect.rs:279-281`), plus
  `status.width() > 0.0`, `status.height() > 0.0`, and
  `status.max.y >= screen.max.y - 40.0` (pinned to the bottom). Tolerance 0.5 px. "Strictly
  inside" is interpreted as "no edge overflows the screen": a pinned bottom bar necessarily
  touches the left, right and bottom edges, so proper-subset containment is impossible by design
  and should not be asserted.
- **(e) Header spans the table well.** Let `inner = well.rect.shrink(2.0)`
  (`table_well` child max rect is `rect.shrink(2.0)`, `src/ui/widgets.rs:486-490`). Assert
  `abs(header.min.x - inner.min.x) <= EPS`, `abs(header.max.x - inner.max.x) <= EPS`,
  `abs(header.width() - inner.width()) <= EPS`; every `HeaderCell` has `width() > 0.5` and
  `!rect.is_negative()`; cells are contiguous (`abs(cell[i].max.x - cell[i+1].min.x) <= EPS`);
  `cell[0].min.x == header.min.x`; the `HeaderFiller` (if present) satisfies
  `filler.min.x == last_cell.max.x` and `filler.width() >= -EPS`; and
  `last_cell.max.x + filler.width() == header.max.x` within EPS. Expected column counts:
  Timers 6, Alarms 6, Stopwatch 4, World 6, Settings none.

Supplementary assertions needed because (a)-(e) do not catch overflow (see Findings 9-11):

- **(f) Containment.** Every leaf is contained in the nearest `RaisedBody` / `GroupBox` /
  `StatusBar` / `TableWell` rect, with 0.5 px tolerance.
- **(g) Cell text.** For every `Cell`, `rect.width() >= content_width + 2.0 - EPS` (cells clip,
  they do not wrap).

Probe sanity test (prevents vacuous passes): for every tab and size assert `Tab == 5`,
`StatusBar == 1`, `StatusPane == 5`, `GroupBox >= 2` (Settings >= 4), `TableWell == 1` for the
four table tabs and `0` for Settings, and `Input >= 1`.

---

## Finding 3: The tab `show()` functions cannot be driven without `DaemonHandle`; introduce `CommandSink`

**Severity:** High (this is the blocker for every geometry test)

**Evidence:**

Every tab and the header take a concrete daemon handle:

- `header::show(..., daemon: &DaemonHandle, ...)` - `src/ui/header.rs:36-41`
- `quick_bar::show(..., daemon: &DaemonHandle, ...)` - `src/ui/quick_bar.rs:36`
- `timers::show(..., daemon: &DaemonHandle, ...)` - `src/ui/tabs/timers.rs:52-60`
- `alarms::show(..., daemon: &DaemonHandle)` - `src/ui/tabs/alarms.rs:41`
- `stopwatch::show(..., daemon: &DaemonHandle, ...)` - `src/ui/tabs/stopwatch.rs:26-31`
- `settings::show(..., daemon: &DaemonHandle)` - `src/ui/tabs/settings.rs:21-26`

Constructing the app in a unit test is not possible: `EfficientTimerApp::new` needs
`&eframe::CreationContext<'_>` and spawns the daemon and the tray (`src/app.rs:61-95`,
`DaemonHandle::spawn` at `src/daemon/mod.rs:42-61`, `spawn_tray` at `src/app.rs:72`). eframe's
`CreationContext` cannot be built without an eframe integration, and the daemon owns real
threads, an audio worker and an NTP worker.

**Fix (seam):**

In `src/daemon/mod.rs`:

```rust
/// Everything the UI needs to talk to the timing backend.
pub trait CommandSink {
    fn send(&self, command: DaemonCommand);
}

impl CommandSink for DaemonHandle {
    fn send(&self, command: DaemonCommand) {
        DaemonHandle::send(self, command); // fully qualified: avoids recursion
    }
}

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
```

Change the listed signatures from `&DaemonHandle` to `&dyn CommandSink` (and the private helpers
`add_timer`, `add_alarm`, `execute` accordingly). `src/app.rs` call sites need no edits:
`&self.daemon` unsize-coerces to `&dyn CommandSink`. `DaemonHandle::send` already degrades instead
of panicking when the daemon is gone (`src/daemon/mod.rs:64-67`), so the trait adds no failure
mode. `NoopSink` records commands, which also enables click-path tests later (feed pointer events,
assert the exact `DaemonCommand`).

Harness function (replicating `src/app.rs:295-407` without the app):

```rust
struct Fixture {
    snapshot: Snapshot,
    config: Config,
    quick: QuickBarState,
    timers: TimersState,
    alarms: AlarmsState,
    stopwatch: StopwatchState,
    world: WorldState,
    settings: SettingsState,
    sink: NoopSink,
    now: Instant,
    now_local: DateTime<Local>,
}

fn run_case(tab: Tab, size: egui::Vec2, fixture: Fixture) -> Vec<probe::Entry> {
    let ctx = test_context(); // Context::default + theme::apply + deterministic fonts
    let Fixture {
        snapshot, config, mut quick, mut timers, mut alarms,
        mut stopwatch, mut world, mut settings, sink, now, now_local,
    } = fixture;
    let mut active = tab;

    run_frames(&ctx, size, 2, |ui| {
        egui::Panel::top("top_chrome")
            .frame(egui::Frame::new().fill(theme::FACE).inner_margin(egui::Margin::same(2)))
            .show(ui, |ui| {
                let title = format!("Efficient Timer v{}", env!("CARGO_PKG_VERSION"));
                let _ = widgets::titlebar(ui, &title, true);
                menu_bar_replica(ui);
                widgets::etched_divider(ui);
                ui.add_space(2.0);
                header::show(
                    ui, &snapshot, &now_local, config.display_precision,
                    &sink, &mut quick, &mut active,
                );
            });
        egui::Panel::bottom("status_bar")
            .frame(egui::Frame::new().fill(theme::FACE))
            .show(ui, |ui| {
                status_bar::show(ui, &snapshot, Some(25_400_000), &now_local);
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::FACE).inner_margin(egui::Margin::same(3)))
            .show(ui, |ui| {
                let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.label()).collect();
                let active_index = Tab::ALL.iter().position(|t| *t == tab).unwrap_or(0);
                let strip = widgets::tab_strip(ui, &labels, active_index);
                widgets::raised_body(ui, |ui| match tab {
                    Tab::Timers => tabs::timers::show(
                        ui, &mut timers, &snapshot, &sink, now, &now_local,
                        config.display_precision,
                    ),
                    Tab::Alarms => tabs::alarms::show(ui, &mut alarms, &snapshot, &sink),
                    Tab::Stopwatch => tabs::stopwatch::show(
                        ui, &mut stopwatch, &snapshot, &sink, now,
                    ),
                    Tab::World => tabs::world::show(
                        ui, &mut world, &mut config, &now_local, config.display_precision,
                    ),
                    Tab::Settings => tabs::settings::show(
                        ui, &mut settings, &snapshot, &mut config, &sink,
                    ),
                });
                strip.paint_selected(ui.painter());
            });
    });
    probe::entries()
}
```

`menu_bar_replica` shows the same three `ui.menu_button` labels ("File", "View", "Help") so the
top chrome height matches the real app; it does not need the app's menu items.

Fixture requirements for non-vacuous tests: `Snapshot` with 2 timers (one running, one finished
and looping), 1 enabled alarm with a `next_fire`, 2 stopwatch laps, 1 active alert, a `Synced`
clock with a server and offset, and `Config::default()` (3 world clocks, NTP Automatic). Build
`now` once with `Instant::now()` and set every `anchor`/`next_fire` relative to it, so results do
not depend on when the test runs.

---

## Finding 4: Flakiness risks and mitigations

**Severity:** Medium

**Evidence:**

| Risk | Where | Why it can flake |
|---|---|---|
| System fonts differ Windows vs Linux | `theme::install_fonts` reads `C:/Windows/Fonts/tahoma.ttf`, `tahomabd.ttf`, `consola.ttf` (`src/ui/theme.rs:71-122`) | Tahoma/Hack metrics differ, moving every text-sized rect and every threshold near 12 px |
| Local timezone | `DateTime<Local>` passed to every tab; `%a`, offsets and "same" labels change with TZ | Different text, different galley widths |
| Wall-clock text | timer `remaining`/end, world preview, next-alarm label | Values change between runs unless the fixture is fixed |
| `Instant::now()` | fixture anchors | Remaining time drifts while the test runs |
| Multi-pass frame | `max_passes = 2` (`memory/mod.rs:280-291`) | The `run_ui` closure runs twice; a naive probe duplicates entries |
| f32 rounding | `resolve_columns` division, `ceil()` tab widths, slider math | Adjacent rects may differ by a few ulps |
| Edge-inclusive intersection | `Rect::intersects` (`emath-0.38.0/src/rect.rs:250-255`) | Adjacent tabs/cells falsely "intersect" |
| ScrollArea settling | always-visible scrollbar, `auto_shrink([false,false])` | Content size can change between frame 1 and 2 |
| NTP era selection uses `SystemTime::now()` | `ntp_seconds_to_unix` (`src/ntp/packet.rs:205-217`) | A timestamp near an era boundary decodes differently depending on the current date; golden vectors are not deterministic forever |
| Alarm tests use `Local::now() + 2 min` | `alarm_soon` (`src/timing/alarm.rs:287-298`), engine `alarm_fires_once_and_advances` (`src/daemon/engine.rs:765-770`) | A DST gap/ambiguity or midnight rollover within those 2 minutes can change the expected next occurrence |
| Daemon storm deadline | `daemon_processes_concurrent_command_storm` 10 s deadline (`src/daemon/mod.rs:278-290`) | Loaded CI runners can exceed it |
| Weak minute guard test | `epoch_minute_is_stable_within_a_minute` skips near the minute boundary (`src/timing/alarm.rs:394-401`) | It can silently assert nothing |
| Socket timing | `query_success_against_mock_server`, `query_times_out_without_reply` (`src/ntp/client.rs:320-341`) | Loopback scheduling jitter, though bounds are generous |
| Parallel test threads | all tests share the process | Setting `TZ` or any global would race; Rust 2024 makes `set_var` unsafe anyway |

**Fix:**

1. Pin fonts in the harness. Add to `src/ui/theme.rs`:

   ```rust
   #[cfg(test)]
   pub(crate) fn test_fonts() -> egui::FontDefinitions {
       let mut fonts = egui::FontDefinitions::default(); // embedded only
       let proportional = fonts
           .families
           .get(&egui::FontFamily::Proportional)
           .cloned()
           .unwrap_or_default();
       fonts
           .families
           .insert(egui::FontFamily::Name(BOLD_FAMILY.into()), proportional);
       fonts
   }
   ```

   and in the harness `theme::apply(&ctx); ctx.set_fonts(theme::test_fonts());`. Better still,
   split `theme::apply` into `install_fonts` + `apply_style`, and have tests call `apply_style`
   then `set_fonts(test_fonts())` so the Windows font directory is never touched.
2. Keep assertions width-based with `EPS = 0.5`, never string-equality on timezone-dependent text.
   If exact text matters, inject a clock/timezone; do not set the process `TZ`.
3. Capture `now` once and make every fixture anchor relative to it.
4. Reset the probe at the top of every pass and assert on frame 2.
5. Use extent-based overlap, never `Rect::intersects`.
6. Refactor `ntp_seconds_to_unix` to `ntp_seconds_to_unix_at(seconds, now_unix_secs)` and test both eras deterministically.
7. Replace `Local::now() + 2 min` alarm fixtures with fixed `chrono_tz` datetimes, or inject the wall clock into the engine.
8. Raise the daemon-storm deadline to 30 s or halve the workload; keep the 800-timer assertion.
9. Replace the conditional `epoch_minute` test with fixed timestamps around a minute boundary.

---

## Finding 5: Existing test inventory and gaps

**Severity:** High (the test suite is broad at the unit level but has zero UI geometry coverage and several untested state-machine edges)

**Evidence - what exists** (144 `#[test]` attributes across the crate):

- Daemon concurrency/stress: `daemon_processes_concurrent_command_storm`, `daemon_shuts_down_cleanly`,
  `hidden_daemon_does_not_publish` (`src/daemon/mod.rs`); `random_command_storm_keeps_invariants`
  (`src/daemon/engine.rs`).
- Alarm DST/midnight: `dst_spring_forward_gap_slides_forward`,
  `dst_fall_back_ambiguous_chooses_earliest`, `next_occurrence_crosses_midnight`,
  `next_occurrence_today_when_ahead`, `next_occurrence_same_day_when_still_ahead`,
  `next_occurrence_respects_weekdays`, `next_occurrence_is_strictly_after`,
  `epoch_minute_is_stable_within_a_minute` (`src/timing/alarm.rs`).
- SNTP: `known_2026_timestamp`, `timestamp_round_trip`, `request_has_expected_header_and_transmit_timestamp`,
  `parses_valid_server_response`, `rejects_short_buffer`, `rejects_client_mode`,
  `rejects_kiss_of_death`, `rejects_zero_transmit_timestamp`, `rejects_unsynchronized_server`,
  `computes_symmetric_adjustment`, `computes_asymmetric_adjustment`, `computes_positive_offset`
  (`src/ntp/packet.rs`); `query_success_against_mock_server`, `query_times_out_without_reply`,
  `query_rejects_origin_mismatch`, `query_rejects_garbage_response`,
  `query_reports_resolution_errors`, `parses_valid_server_specs`, `rejects_invalid_server_specs`
  (`src/ntp/client.rs`).
- Parser: `parses_simple_durations`, `parses_compound_durations`, `rejects_bad_durations`,
  `parses_alarm_times`, `rejects_bad_times`, `parses_city_pairs`, `rejects_unknown_city_pairs`,
  `empty_and_unknown_inputs`, `max_duration_boundary` (`src/parser.rs`).
- Config roundtrip/atomic save: `default_config_round_trips_through_toml`, `partial_config_uses_defaults`,
  `load_missing_file_returns_defaults_without_warning`, `load_corrupt_file_returns_defaults_with_warning`,
  `save_atomic_creates_parents_and_replaces_existing`, `alarm_config_to_spec_clamps_values`,
  `server_spec_resolves_presets_and_validates_custom` (`src/config.rs`).
- UI: only non-rendering unit tests - `icon_kinds_are_distinct`, `columns_fill_available_width_exactly`,
  `columns_share_between_stretch_columns`, `columns_clamp_to_minimum_width`,
  `titlebar_response_defaults_are_inert` (`src/ui/widgets.rs`); `sync_status_without_data_is_off`,
  `health_only_for_synced` (`src/ui/tabs/settings.rs`); `parses_hms_and_human_durations`,
  `sound_from_trims_and_maps_empty` (`src/ui/tabs/timers.rs`); `parses_valid_times`,
  `rejects_invalid_times`, `repeat_labels_are_human_readable` (`src/ui/tabs/alarms.rs`);
  `diff_labels`, `preview_time_scrubs_both_directions`, `suggestions_rank_exact_matches_first`,
  `pushing_cities_deduplicates`, `resolve_uses_the_alias_table` (`src/ui/tabs/world.rs`);
  `dubai_to_tokyo_is_five_hours_ahead`, `london_to_new_york_is_behind`
  (`src/ui/quick_bar.rs`); `lerp_color_endpoints_and_midpoint`,
  `apply_and_font_fallback_do_not_panic`, `font_helpers_are_consistent` (`src/ui/theme.rs`).

**Fix - gaps that must be added (proposed test names):**

Multi-timer start/pause/reset/loop (`src/daemon/engine.rs`, `src/timing/timer.rs`):

- `three_timers_change_independently` - add three timers, pause the middle, reset the last,
  start the first, assert each timer's `remaining`/`running` only where expected.
- `looping_timer_restarts_while_another_alert_is_active` - one timer loops while a second fires;
  assert the loop's `PlayAlert` is deferred until the alert queue empties.
- `delete_one_timer_keeps_its_siblings_and_ids` (also exercises `discard_alerts_for`).
- `snooze_affects_only_the_alerted_timer`.

No-double-fire minute guard (`src/timing/alarm.rs`, `src/daemon/engine.rs`):

- `two_alarms_in_the_same_minute_both_fire_once`.
- `snooze_then_tick_in_the_same_minute_does_not_refire`.
- `backward_clock_jump_then_forward_does_not_refire_within_grace`.
- `fall_back_duplicate_wall_time_fires_once_per_epoch_minute` - documents the two-occurrence
  behavior of `epoch_minute` during the repeated DST hour.

Sleep/wake recovery (`src/daemon/engine.rs`, `src/clock.rs`, `src/ntp/sync.rs`):

- `sleep_jump_reschedules_alarms_and_does_not_fire_stale_ones`.
- `sleep_jump_does_not_advance_paused_timers` and `sleep_jump_advances_running_timers` - the first
  is the intended `Instant`-based behavior; the second depends on whether the platform's
  `Instant` includes suspend, so assert the documented behavior per platform or inject deltas.
- `jump_threshold_is_exclusive` - exactly 2000 ms is not a jump, 2001 ms is
  (`JumpDetector::check` uses `>`, `src/clock.rs:225`).
- `backward_then_forward_jump_resyncs_once`.
- `wake_in_auto_mode_requests_ntp_immediately` (partly covered by
  `wake_triggers_immediate_sync_only_in_auto_mode`) plus a daemon-level
  `visible_after_hidden_publishes_again`.

Kiss-of-death / outlier rejection (`src/ntp/client.rs`, `src/ntp/packet.rs`):

- `query_surfaces_kiss_of_death` - mock server returns stratum 0 with `RATE`.
- `query_rejects_implausible_offset` - mock server returns a time 2 days off;
  `NtpError::ImplausibleOffset` currently has no test.
- `offset_just_under_one_day_is_accepted` - boundary of `MAX_PLAUSIBLE_OFFSET_MS`.
- There is no multi-sample outlier rejection today: only a single-sample plausibility bound in
  `client::query`. If one is added, test `median_of_samples_rejects_one_bad_server` and
  `engine_rejects_implausible_ntp_sample` (the engine accepts any `NtpResult` without re-checking).

Quick parser table (`src/parser.rs`):

- `quick_command_table` - one table of `(input, expected)` covering `"25m"`, `"1h 30m 10s"`,
  `"1h30m"`, `"1.5h"`, `"90"`, `"500ms"`, `"25 m"`, `"14:30"`, `"at 7:05"`, `"00:00"`,
  `"23:59"`, `"24:00"` (InvalidTime), `"00:05:00"` (InvalidTime - the quick bar does not accept
  HH:MM:SS), `"1:2:3"` (InvalidTime), `"dubai to tokyo"`, `"NYC to London"`, `"dubai to atlantis"`,
  `""`, `"   "`, `"banana"`, `"1h banana"`, `"999h 1m"` (over MAX_DURATION), `"1000h"`,
  `"0m"`, `"-5m"`, `"1.5.5h"`, `"1e9h"`.

Atomic config save/load (`src/config.rs`):

- `config_round_trips_with_every_field_set` - alarms with days/sound/enabled, custom NTP,
  `window_size: Some([...])`, `native_frame: true`.
- `concurrent_atomic_saves_never_expose_a_partial_file` - N writer threads alternate two configs,
  one reader loops `Config::load` and asserts it only ever sees A or B (never defaults with a
  warning).
- `save_atomic_reports_error_when_parent_is_a_file` - deterministic cross-platform failure path.
- `unknown_toml_fields_are_ignored` - forward compatibility.
- `window_size_is_sanitized` - `Config::load` currently accepts NaN/negative sizes and
  `src/main.rs:30` passes them to `ViewportBuilder::with_inner_size`; either validate on load or
  clamp in `main`.

Daemon concurrency stress (`src/daemon/mod.rs`):

- `concurrent_start_pause_reset_loop_on_shared_timers` - workers operate on the same timer IDs.
- `send_after_daemon_exit_is_a_noop` - drop the daemon, then send from a cloned sender; no panic.
- `snapshot_queue_saturation_does_not_block_the_daemon` - fill `UPDATE_QUEUE`, keep ticking.
- `every_published_snapshot_is_consistent` - add `Snapshot::check_invariants` (unique IDs,
  `remaining_ms <= total_ms`, anchors consistent) and validate every received snapshot.
- `shutdown_while_producers_are_sending` - drop while 4 threads are mid-storm.

Alarm DST/midnight (`src/timing/alarm.rs`):

- `southern_hemisphere_dst_spring_forward` (Australia/Sydney),
- `half_hour_dst_shift` (Australia/Lord_Howe),
- `midnight_dst_transition` (America/Santiago / Asia/Beirut),
- `leap_day_and_year_boundary`,
- `fall_back_second_occurrence_is_documented`,
- `snooze_across_dst`.

SNTP bit-exact vectors (`src/ntp/packet.rs`):

- `request_is_bit_exact_for_2026_epoch` - `build_request(UNIX_EPOCH + 1_767_225_600 s)` equals the
  48-byte golden vector: `23 00 ... 00 ED 00 37 80 00 00 00 00` (first byte `0x23`, transmit
  seconds `0xED003780`, zero fraction).
- `parse_bit_exact_server_response` - a hard-coded 48-byte packet (hex literal) with known
  origin/receive/transmit and stratum 2 decodes to exact `SystemTime`s.
- `fraction_half_second_is_not_time_dependent` - the current era selection makes
  `ntp_timestamp_to_system_time(0, 0x8000_0000)` resolve near 2036, not 1900; requires the
  injected-`now` refactor.
- `accepts_version_3`, `accepts_leap_indicator_1_and_2`, `rejects_kiss_code_non_ascii`.

UI geometry itself has no existing test at all; the harness from Findings 2-3 is the first.

---

## Finding 6: Clippy under `--all-targets -- -D warnings` lints the probe; keep it lint-clean

**Severity:** Medium

**Evidence:**

`cargo clippy --all-targets -- -D warnings` includes the library test target, so `#[cfg(test)]`
code is linted. `src/lib.rs:1` is
`#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`; under `cfg(test)` those
denies are off, but every other warn-by-default clippy/rustc lint is promoted to an error by
`-D warnings`. `AGENTS.md:29-34` additionally requires that production paths never panic.

The probe itself is test-only, so `unwrap`/`expect` there would satisfy the crate lint but not the
AGENTS rule's spirit; avoid them anyway. The `CommandSink` refactor and the `show` signature
changes are production code and must introduce no panic path (they don't: `DaemonHandle::send`
already degrades, `src/daemon/mod.rs:64-67`).

**Fix - lint checklist for the probe and harness:**

- Put the probe module **before** `#[cfg(test)] mod tests` in `widgets.rs`
  (`clippy::items_after_test_module`).
- Use `type Map = BTreeMap<Key, Entry>;` to avoid `clippy::type_complexity`.
- Use `thread_local! { static X: RefCell<Map> = const { RefCell::new(BTreeMap::new()) }; }` to
  satisfy `clippy::missing_const_for_thread_local` if pedantic lints are ever enabled.
- Never write `map.insert(...);` as an expression statement: `Option` is `#[must_use]`. Bind with
  `let _previous = ...;` (underscore prefix avoids `unused_variables`; avoids
  `clippy::drop_non_drop` from a `drop(...)` workaround).
- Prefer `unwrap_or_else` over `unwrap_or` with an allocating default (`clippy::or_fun_call`).
- Use inline format args: `format!("{tab:?} {size:?}")` (`clippy::uninlined_format_args`).
- Avoid `vec![...]` for fixed iteration (`clippy::useless_vec`); use arrays.
- Build `Config` with struct update syntax, not `let mut c = Config::default(); c.ntp = ...`
  (`clippy::field_reassign_with_default`).
- Keep harness functions under seven parameters by passing a `Fixture`/`Case` struct
  (`clippy::too_many_arguments`).
- Sort `f32` keys with `total_cmp`, not `partial_cmp(...).unwrap()`
  (`clippy::unnecessary_sort_by` / no unwrap).
- Do not add a `len()` without `is_empty()` on a wrapper type
  (`clippy::len_without_is_empty`).
- Derive `Default` for `NoopSink` instead of a manual `new` (`clippy::new_without_default`).
- The geometry tests must be a **unit-test module inside the library**
  (`#[cfg(test)] mod geometry_tests;` in `src/ui/mod.rs`). An integration test in `tests/`
  compiles the library without `cfg(test)`, so `widgets::probe` and `NoopSink` would not exist and
  `pub(crate)` items would be unreachable.
- No `#[allow(...)]` should be needed; if one is, it must be justified, not used to hide a real
  warning.

---

## Finding 7: Two text inputs are narrower than the text they must show (assertion c will fail)

**Severity:** High

**Evidence:**

The theme sets `style.spacing.button_padding = Vec2::new(8.0, 3.0)` (`src/ui/theme.rs:132`).
`TextEdit` uses `inner_margin: style.spacing.button_padding.into()` plus a stroke
(`egui-0.38.0/src/theme/default_style.rs:150-159`), and
`allocate_width = desired_width.at_most(available_width).at_least(min_size.x)`
(`egui-0.38.0/src/widgets/text_edit/builder.rs:578-584`). So the text area is roughly
`desired_width - 16 - stroke`, and at very narrow window widths it can shrink below
`desired_width` as well.

Monospace at 12 px: the bundled Hack advance is about 0.6 em, i.e. ~7.2 px per glyph. The
conclusion below only needs advance > 6.25 px for the duration field and > 6.8 px for the time
field, so it is robust to small metric differences.

| Field | desired_width | Text | Galley ~ | Required (galley + 12) | Inner text width | Verdict |
|---|---|---|---|---|---|---|
| timers duration (`src/ui/tabs/timers.rs:62-66`) | 62 | `00:05:00` / `00:15:00` | 8 x 7.2 = 57.6 | 69.6 | ~44-46 | **FAIL** both c and visible clipping |
| alarms time (`src/ui/tabs/alarms.rs:46-49`) | 46 | `07:00` / `23:59` | 5 x 7.2 = 36.0 | 48.0 | ~28-30 | **FAIL** both c and visible clipping |
| quick command (`src/ui/quick_bar.rs:37-39`) | available - 48 ~ 409 @520 | hint 28 chars | ~160 | ~172 | ~391 | pass |
| world search (`src/ui/tabs/world.rs:34-37`) | available - 48 ~ 448 | hint ~18 chars | ~100 | ~112 | ~430 | pass |
| timers/alarms sound (`timers.rs:86-90`, `alarms.rs:78-81`) | available - 30 ~ 466 | hint ~43 chars | ~250 | ~262 | ~448 | pass |
| alarms label (`alarms.rs:50-54`) | available - 160 ~ 336 | `Wake` | ~25 | ~37 | ~318 | pass |
| settings custom server (`src/ui/tabs/settings.rs:133-138`) | 200 | hint 30 chars | ~165-180 | ~177-192 | ~182 | borderline; outer may pass, inner may clip |

The duration and time fields are the examples the task names (`00:15:00`, `23:59`); they fail even
at the outer-rect tolerance, so assertion (c) is a genuine CI red, not a theoretical one.

**Fix:**

- Timers duration: `desired_width(80.0)` (or size to `mono_font(12.0)` x 9 glyphs + 16 + stroke).
- Alarms time: `desired_width(60.0)`.
- Settings custom endpoint: `desired_width(240.0)`.
- Prefer a helper `widgets::text_input(ui, text, hint, mono)` that computes
  `max(desired, galley(text or hint) + 16 + stroke + 12)` so the guarantee is enforced by
  construction rather than by magic numbers.
- Keep assertion (c) as specified (outer rect) and add the stricter inner-rect check as (c').

---

## Finding 8: The selected tab overlaps the first group-box title (assertion a on title rects fails)

**Severity:** Medium (visual defect; title is partly hidden)

**Evidence:**

- `tab_strip`: `TAB_HEIGHT = 20.0`, `LOWER = 2.0`; the selected tab rect is
  `Vec2::new(w, TAB_HEIGHT + LOWER)` starting at the strip top
  (`src/ui/widgets.rs:359-380`). Selected tab bottom = `strip.bottom + 2`.
- `raised_body` gives its child `rect.shrink(3.0)` (`src/ui/widgets.rs:433-443`), so the first
  group box's frame top = `strip.bottom + 3`.
- `paint_group_box` draws the title at `rect.top() - galley.size().y / 2.0`
  (`src/ui/widgets.rs:463-470`). A ~14 px title therefore spans roughly
  `[strip.bottom - 4, strip.bottom + 10]`, overlapping the selected tab by ~6 px vertically.
- Horizontally the overlap exists for the first two tabs: the selected "Timers" tab spans roughly
  x = 3..64 and the "Create Timer" title spans x = 11..86; "Alarms" spans roughly 64..122 and
  "Create Alarm" 11..90. Later tabs start beyond the title.
- Paint order makes it visible: the body (and title) is drawn first, then
  `strip.paint_selected(ui.painter())` (`src/app.rs:370-407`), so the selected tab paints over the
  title; inactive tabs are painted before the body and the title paints over them.

Assertion (a) against `GroupBox` frame rects passes because the frame starts 1 px below the
selected tab. Against `GroupBoxTitle` rects it fails. That is exactly why the probe must record
the title mask rect, not only the frame.

**Fix:**

- Increase the top inset of `raised_body` by the title overhang, e.g. child max rect
  `Rect::from_min_max(rect.min + vec2(3.0, 8.0), rect.max - vec2(3.0, 3.0))`; or
- Paint the group title inside the frame (`text_pos.y = rect.top() + 1.0`) so it never leaves the
  group box; or
- Special-case the first group box after a tab strip with extra top padding.
- Add the `GroupBoxTitle` probe and include it in assertion (a).

---

## Finding 9: Table rows consume the scrollbar reserve with item spacing (containment fails)

**Severity:** Medium

**Evidence:**

`theme::apply` sets `style.spacing.item_spacing = Vec2::new(4.0, 3.0)` (`src/ui/theme.rs:130`).
`table_row` creates a child UI with the parent style and a left-to-right layout
(`src/ui/widgets.rs:522-536`), so every widget in the row is separated by 4 px. Each tab computes
`resolve_columns(ui.available_width() - SCROLLBAR_RESERVE, ...)` with `SCROLLBAR_RESERVE = 14`
(`src/ui/widgets.rs:14`, timers 107-115, alarms 104-111, stopwatch 84-90, world 88-95). Therefore
the sum of column widths is `available - 14`, but the row content is

`(available - 14) + 4 * (widget_count - 1)`.

- World (6 widgets): `available + 6` -> 6 px under the always-visible scrollbar.
- Alarms (6): `available + 6`.
- Timers (8): `available + 14` -> exactly fills the reserve.
- Stopwatch (4): `available - 2` -> fits.

The last widget in world/alarms rows is the delete icon, so it is partially covered by the
scrollbar (14 px wide, `theme.rs:135-137`). Assertion (b) still passes: widgets are sequential,
they do not intersect each other. Assertion (f) containment against the row/content rect fails.

**Fix:**

- Set `ui.spacing_mut().item_spacing.x = 0.0` inside `table_row` (cells already carry their own
  clip rects and text offsets), and drop or reduce `SCROLLBAR_RESERVE`; or
- size `SCROLLBAR_RESERVE` as `14 + 4 * (widget_count - 1)` per table; or
- build rows with `egui::Grid` and explicit zero spacing.
- Add the containment assertion (f) so this class of overflow is visible.

---

## Finding 10: Fixed table columns clip their own cell text

**Severity:** Medium

**Evidence:**

`cell_colored` lays out the text and clips it to the cell rect
(`ui.painter().with_clip_rect(rect)`, `src/ui/widgets.rs:543-565`). With Hack at 11 px the
advance is ~6.6 px:

| Cell | Column width | Worst text | Glyphs | Text ~ | Verdict |
|---|---|---|---|---|---|
| Stopwatch Split / Total (`stopwatch.rs:86-88`) | 74 | `HH:MM:SS.mmm` | 12 | 79.4 | clips always |
| Alarms Next (`alarms.rs:109-112`) | 66 | `Snooze 07:30` | 11 | 72.8 | clips when snoozed |
| Timers Remaining (`timers.rs:107-109`) | 76 | `HH:MM:SS.mmm` | 12 | 79.4 | clips in millisecond precision |
| World Date (`world.rs:91-93`) | 66 | `YYYY-MM-DD` | 10 | 66.2 | borderline |
| World Local Time | 58 | `HH:MM:SS` | 8 | 53.0 | fits |
| World UTC | 44 | `+05:30` | 6 | 39.7 | fits |
| World Diff | 38 | `+5:30` | 5 | 33.1 | fits |
| Alarms Time | 40 | `07:30` | 5 | 33.1 | fits |

Header cells are wide enough (assertion e passes), but data cells are not. The clipping is silent:
no ellipsis, no tooltip.

**Fix:**

- Widen Stopwatch Split/Total to 84, Alarms Next to 78, Timers Remaining to 88; or
- Change `cell_colored` to truncate with an ellipsis and attach the full text as a tooltip; or
- Make these columns `ColumnWidth::Stretch` with a minimum.
- Add assertion (g) using the cell content width already recorded by the probe.

---

## Finding 11: The long Settings alert label overflows the 520 px layout

**Severity:** Low (cosmetic overflow, clipped by the central panel)

**Evidence:**

`src/ui/tabs/settings.rs:186-193` puts `widgets::button("Test Alert Chime")`, an icon button and
the 85-character label "Alerts also post a desktop notification; audio degrades to visual when no
device exists." in one `ui.horizontal`. `Ui::wrap_mode()` returns `TextWrapMode::Extend` for a
horizontal non-wrapping layout (`egui-0.38.0/src/ui.rs:628-645`), so the label does not wrap.
Estimated widths at 520 px: button ~101, icon 20, label ~425, spacing ~12 -> ~558, against a
group-box content width of ~484 (central 514, raised-body inner 508, group margins 12). The label
therefore extends ~74 px beyond the group box and is clipped by the panel. Assertion (b) passes
(no overlap), which is why containment (f) is needed.

**Fix:**

- Put the label on its own line in a `ui.vertical`, or use `ui.label(...).wrap()` /
  `Label::new(...).wrap_mode(TextWrapMode::Wrap)`.
- Or shorten the text to a tooltip.
- Add the containment assertion (f).

---

## File-by-file change list

| File | Change |
|---|---|
| `src/daemon/mod.rs` | Add `pub trait CommandSink`; `impl CommandSink for DaemonHandle`; `#[cfg(test)] NoopSink` + impl; new tests `send_after_daemon_exit_is_a_noop`, `concurrent_start_pause_reset_loop_on_shared_timers`, `snapshot_queue_saturation_does_not_block_the_daemon`, `shutdown_while_producers_are_sending`. |
| `src/daemon/engine.rs` | Tests: `three_timers_change_independently`, `looping_timer_restarts_while_another_alert_is_active`, `delete_one_timer_keeps_its_siblings_and_ids`, `snooze_affects_only_the_alerted_timer`, `sleep_jump_reschedules_alarms_and_does_not_fire_stale_ones`, `two_alarms_in_the_same_minute_both_fire_once`, `snooze_then_tick_in_the_same_minute_does_not_refire`. |
| `src/daemon/snapshot.rs` | Optional `impl Snapshot { pub fn check_invariants(&self) -> Result<(), String> }` for the snapshot-stream test. |
| `src/ui/widgets.rs` | Add `#[cfg(test)] pub(crate) mod probe` (Kind/Entry/Map/reset/record/record_with_content/record_input/entries/entries_of); add `#[cfg(test)]` records in `button_enabled`, `toggle_button`, `checkbox`, `radio`, `icon_button`, `tab_strip` (strip + each tab), `raised_body`, `group_box` (frame + title), `table_well`, `table_row`, `list_header` (row + cells + filler), `cell_colored`, `led`, `status_pane`, `progress_bar`. Keep the probe module before `mod tests`. |
| `src/ui/theme.rs` | Split `apply` into `install_fonts` + `apply_style`; add `#[cfg(test)] pub(crate) fn test_fonts() -> egui::FontDefinitions`; test `test_fonts_are_platform_independent`. |
| `src/ui/header.rs` | `daemon: &dyn CommandSink` (line 40). No layout change. |
| `src/ui/quick_bar.rs` | `show(..., daemon: &dyn CommandSink, ...)`, `execute(..., daemon: &dyn CommandSink, ...)`; probe the quick input with its hint when empty. |
| `src/ui/status_bar.rs` | Probe the outer `Frame::show` response as `StatusBar`; probe each `status_pane` frame. |
| `src/ui/tabs/timers.rs` | `show(..., daemon: &dyn CommandSink, ...)` and `add_timer(..., daemon: &dyn CommandSink, ...)`; probe name/duration/sound inputs; widen duration input to 80. |
| `src/ui/tabs/alarms.rs` | `show(..., daemon: &dyn CommandSink)` and `add_alarm`; probe time/label/sound inputs; widen time input to 60. |
| `src/ui/tabs/stopwatch.rs` | `show(..., daemon: &dyn CommandSink, ...)`; widen Split/Total columns. |
| `src/ui/tabs/world.rs` | Probe search input; widen the Date column or truncate; no signature change. |
| `src/ui/tabs/settings.rs` | `show(..., daemon: &dyn CommandSink)`; probe custom endpoint input; widen it to 240; wrap the long alert label. |
| `src/ui/mod.rs` | Add `#[cfg(test)] mod geometry_tests;`. |
| `src/ui/geometry_tests.rs` | **New** (cfg(test), unit test inside the library): `raw_input`, `run_frames`, `test_context`, `Fixture`, `run_case`, `menu_bar_replica`, assertion helpers `overlaps`/`same_row`/`assert_no_overlap`/`assert_inside`, and tests `tab_strip_never_intersects_group_boxes`, `toolbar_leaves_never_overlap`, `inputs_always_leave_room_for_their_text`, `status_bar_stays_inside_the_screen`, `table_headers_span_the_whole_well`, `probe_records_every_widget_family` (each loops `Tab::ALL` x `[(520.0, 480.0), (680.0, 560.0)]`). |
| `src/app.rs` | No signature edits required (unsized coercion `&DaemonHandle -> &dyn CommandSink`), but review the call sites at 329-335, 371-402; optionally make the coercion explicit for readability. |
| `src/timing/alarm.rs` | Tests: southern-hemisphere DST, Lord Howe 30-minute shift, midnight DST, leap day/year boundary, fall-back second occurrence, snooze across DST; replace `Local::now() + 2 min` fixtures with fixed `chrono_tz` times; replace the conditional `epoch_minute` test. |
| `src/clock.rs` | Test `jump_threshold_is_exclusive`; document that sleep detection assumes `Instant` does not advance across suspend. |
| `src/ntp/packet.rs` | Inject `now` into era resolution (`ntp_seconds_to_unix_at`); tests `request_is_bit_exact_for_2026_epoch`, `parse_bit_exact_server_response`, `fraction_half_second_is_not_time_dependent`, `accepts_version_3`, `accepts_leap_indicator_1_and_2`, `rejects_kiss_code_non_ascii`. |
| `src/ntp/client.rs` | Tests `query_surfaces_kiss_of_death`, `query_rejects_implausible_offset`, `offset_just_under_one_day_is_accepted`; optional multi-sample outlier selection + `median_of_samples_rejects_one_bad_server`. |
| `src/parser.rs` | Add `quick_command_table` (table-driven, cases listed in Finding 5). |
| `src/config.rs` | Tests `config_round_trips_with_every_field_set`, `concurrent_atomic_saves_never_expose_a_partial_file`, `save_atomic_reports_error_when_parent_is_a_file`, `unknown_toml_fields_are_ignored`, `window_size_is_sanitized`. |
| `Cargo.toml` | No new dependencies: `egui` is already a direct dependency and `tempfile` is already a dev-dependency. |
