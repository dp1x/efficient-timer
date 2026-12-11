//! Lightweight resident/private-memory lookup for the status bar.
//!
//! Windows uses a direct `K32GetProcessMemoryInfo` call with
//! `PROCESS_MEMORY_COUNTERS_EX` (no extra crates); Linux reads `VmRSS` and
//! `RssAnon` from `/proc/self/status`.

/// A snapshot of the process memory footprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryReport {
    /// Private committed bytes, excluding pages shared with other processes.
    pub private_bytes: u64,
    /// Resident pages, including shared DLL/driver pages.
    pub working_set_bytes: u64,
}

/// Current process memory, if the platform exposes it.
pub fn process_memory() -> Option<MemoryReport> {
    imp::process_memory()
}

/// Private committed bytes, if the platform exposes it.
///
/// Compatibility helper for the status bar; prefer [`process_memory`] when both
/// figures are needed.
pub fn process_memory_bytes() -> Option<u64> {
    process_memory().map(|report| report.private_bytes)
}

#[cfg(target_os = "windows")]
mod imp {
    use super::MemoryReport;

    /// Win32 `PROCESS_MEMORY_COUNTERS_EX` layout (see psapi.h): the base
    /// `PROCESS_MEMORY_COUNTERS` fields followed by `PrivateUsage`. Most fields
    /// are only written by the OS, so suppress the never-read warning for them.
    #[repr(C)]
    #[derive(Default)]
    #[allow(dead_code)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[allow(non_snake_case)] // Win32 export names
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
    }

    pub fn process_memory() -> Option<MemoryReport> {
        let mut counters = ProcessMemoryCountersEx {
            cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
            ..ProcessMemoryCountersEx::default()
        };
        let cb = counters.cb;
        // SAFETY: `counters` is a valid, correctly sized PROCESS_MEMORY_COUNTERS_EX
        // (cb is its own size) and GetCurrentProcess returns a pseudo-handle that
        // must not be closed.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, cb) };
        (ok != 0).then_some(MemoryReport {
            private_bytes: counters.private_usage as u64,
            working_set_bytes: counters.working_set_size as u64,
        })
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::MemoryReport;

    /// Parse a `/proc/self/status` field such as `VmRSS:` into bytes.
    fn status_bytes(status: &str, key: &str) -> Option<u64> {
        let rest = status.lines().find_map(|line| line.strip_prefix(key))?;
        let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
        Some(kb * 1024)
    }

    pub fn process_memory() -> Option<MemoryReport> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let working_set_bytes = status_bytes(&status, "VmRSS:")?;
        // RssAnon (kernel >= 4.5) is the private anonymous resident set; fall
        // back to the working set when the kernel does not report it.
        let private_bytes = status_bytes(&status, "RssAnon:").unwrap_or(working_set_bytes);
        Some(MemoryReport {
            private_bytes,
            working_set_bytes,
        })
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod imp {
    use super::MemoryReport;

    pub fn process_memory() -> Option<MemoryReport> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn reports_plausible_memory() {
        let report = process_memory().expect("memory info must be available on Windows/Linux");
        assert!(report.working_set_bytes > 0);
        assert!(
            report.working_set_bytes < 1 << 40,
            "implausibly large working set"
        );
        assert!(report.private_bytes > 0);
        assert!(
            report.private_bytes < 1 << 40,
            "implausibly large private bytes"
        );
        #[cfg(target_os = "linux")]
        assert!(report.private_bytes <= report.working_set_bytes);
        assert_eq!(process_memory_bytes(), Some(report.private_bytes));
    }
}
