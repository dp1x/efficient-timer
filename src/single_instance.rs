//! Single-instance guard: an exclusive OS lock on a file in the app config dir.
//!
//! `File::try_lock` (stable since Rust 1.89) maps to `LockFileEx` on Windows and
//! `flock` on Unix. The lock is released when the handle is closed - including
//! when the process dies - so there is no stale-lock problem.

use std::fs::{File, TryLockError};
use std::path::Path;

use tracing::warn;

/// Title of the main window, used to locate an already-running instance.
#[cfg(target_os = "windows")]
const WINDOW_TITLE: &str = "Efficient Timer";

/// Result of trying to become the single running instance.
pub enum InstanceOutcome {
    /// This process owns the lock; keep it alive for the process lifetime.
    Primary(InstanceLock),
    /// Another instance is already running.
    AlreadyRunning,
}

/// Held for the lifetime of the process to keep the instance lock.
pub struct InstanceLock {
    // The OS lock is released when this handle is dropped or the process exits.
    // `None` only when no lock file could be created at all; the app then runs
    // without single-instance protection instead of refusing to start.
    _file: Option<File>,
}

/// Try to become the only running instance.
///
/// `config_dir` is created if missing. Environmental failures (for example a
/// read-only config dir) are logged and the app continues without
/// single-instance protection rather than refusing to start.
pub fn acquire(config_dir: &Path) -> InstanceOutcome {
    let Some(file) = open_lock_file(config_dir) else {
        return InstanceOutcome::Primary(InstanceLock { _file: None });
    };
    match file.try_lock() {
        Ok(()) => InstanceOutcome::Primary(InstanceLock { _file: Some(file) }),
        Err(TryLockError::WouldBlock) => {
            activate_existing_instance();
            InstanceOutcome::AlreadyRunning
        }
        Err(TryLockError::Error(err)) => {
            warn!("could not lock the instance file ({err}); continuing without single-instance protection");
            InstanceOutcome::Primary(InstanceLock { _file: Some(file) })
        }
    }
}

fn open_lock_file(config_dir: &Path) -> Option<File> {
    if let Err(err) = std::fs::create_dir_all(config_dir) {
        warn!("could not create '{}' ({err})", config_dir.display());
    }
    let path = config_dir.join("instance.lock");
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
    {
        Ok(file) => Some(file),
        Err(err) => {
            warn!(
                "could not open '{}' ({err}); continuing without single-instance protection",
                path.display()
            );
            None
        }
    }
}

#[cfg(target_os = "windows")]
fn activate_existing_instance() {
    focus_existing_window();
}

#[cfg(not(target_os = "windows"))]
fn activate_existing_instance() {
    tracing::info!("another Efficient Timer instance is already running; exiting");
}

/// Best-effort bring the already-running window to the foreground.
#[cfg(target_os = "windows")]
fn focus_existing_window() {
    use std::ffi::c_void;

    const SW_RESTORE: i32 = 9;

    #[allow(non_snake_case)] // Win32 export names
    unsafe extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> *mut c_void;
        fn ShowWindow(window: *mut c_void, command: i32) -> i32;
        fn SetForegroundWindow(window: *mut c_void) -> i32;
    }

    let title: Vec<u16> = WINDOW_TITLE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `title` is a NUL-terminated UTF-16 string that outlives the call and
    // a null class name asks FindWindowW to match any top-level window class.
    let window = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if window.is_null() {
        return;
    }
    // SAFETY: `window` is a live top-level window handle returned by FindWindowW;
    // SW_RESTORE un-minimizes it before it is brought to the foreground.
    unsafe {
        ShowWindow(window, SW_RESTORE);
        SetForegroundWindow(window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_acquire_wins_and_second_sees_already_running() {
        let dir = tempfile::tempdir().expect("temp dir");
        let first = acquire(dir.path());
        assert!(matches!(first, InstanceOutcome::Primary(_)));
        assert!(dir.path().join("instance.lock").exists());
        let second = acquire(dir.path());
        assert!(matches!(second, InstanceOutcome::AlreadyRunning));
    }

    #[test]
    fn dropping_the_lock_releases_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let first = acquire(dir.path());
        assert!(matches!(first, InstanceOutcome::Primary(_)));
        drop(first);
        let second = acquire(dir.path());
        assert!(matches!(second, InstanceOutcome::Primary(_)));
    }

    #[test]
    fn acquire_creates_the_config_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let nested = dir.path().join("a").join("b");
        let outcome = acquire(&nested);
        assert!(matches!(outcome, InstanceOutcome::Primary(_)));
        assert!(nested.join("instance.lock").exists());
    }
}
