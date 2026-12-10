//! Lightweight resident-memory (RSS) lookup for the status bar.
//!
//! Windows uses a direct `K32GetProcessMemoryInfo` call (no extra crates);
//! Linux reads `VmRSS` from `/proc/self/status`.

/// Current process resident memory in bytes, if the platform exposes it.
pub fn process_memory_bytes() -> Option<u64> {
    imp::process_memory_bytes()
}

#[cfg(target_os = "windows")]
mod imp {
    /// Win32 `PROCESS_MEMORY_COUNTERS` layout (see psapi.h). Most fields are
    /// only written by the OS, so suppress the never-read warning for them.
    #[repr(C)]
    #[derive(Default)]
    #[allow(dead_code)]
    struct ProcessMemoryCounters {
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
    }

    #[allow(non_snake_case)] // Win32 export names
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }

    pub fn process_memory_bytes() -> Option<u64> {
        let mut counters = ProcessMemoryCounters::default();
        counters.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
        let cb = counters.cb;
        // SAFETY: `counters` is a valid, correctly sized PROCESS_MEMORY_COUNTERS and
        // GetCurrentProcess returns a pseudo-handle that must not be closed.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, cb) };
        (ok != 0).then_some(counters.working_set_size as u64)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub fn process_memory_bytes() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let rest = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))?;
        let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
        Some(kb * 1024)
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod imp {
    pub fn process_memory_bytes() -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn reports_plausible_rss() {
        let bytes = process_memory_bytes().expect("RSS must be available on Windows/Linux");
        assert!(bytes > 0);
        assert!(bytes < 1 << 40, "implausibly large RSS: {bytes}");
    }
}
