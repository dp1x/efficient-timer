//! Structured rotating file logging to the OS app log directory.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

/// Keeps the non-blocking log writer alive for the process lifetime.
pub struct LoggingGuard {
    _guard: WorkerGuard,
}

/// Initialize daily-rotating file logging under `log_dir`.
///
/// Returns `None` when a global subscriber is already installed (e.g. in tests)
/// or the directory cannot be used; logging is best-effort and never fatal.
pub fn init(log_dir: &Path) -> Option<LoggingGuard> {
    if std::fs::create_dir_all(log_dir).is_err() {
        return None;
    }
    let appender = tracing_appender::rolling::daily(log_dir, "efficient-timer.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,efficient_timer=debug"));
    let installed = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_thread_names(true)
        .try_init()
        .is_ok();
    if installed {
        Some(LoggingGuard { _guard: guard })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_creates_the_log_directory() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log_dir = dir.path().join("logs").join("nested");
        // In the test binary a global subscriber may already exist, so the
        // return value is not asserted; the directory must still be created.
        let _guard = init(&log_dir);
        assert!(log_dir.is_dir());
    }
}
