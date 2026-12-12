//! Hardware facts used for the automatic low-resource mode.

use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub total_memory_mb: u64,
    pub available_memory_mb: u64,
    pub logical_cpus: usize,
    /// True when automatic low-resource mode should switch on (RAM at/below ~4 GB or little free memory).
    pub low_resource_recommended: bool,
}

pub fn system_info() -> SystemInfo {
    let (total, avail) = memory_mb();
    let logical_cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    SystemInfo {
        total_memory_mb: total,
        available_memory_mb: avail,
        logical_cpus,
        low_resource_recommended: recommend_low_resource(total, avail),
    }
}

pub fn recommend_low_resource(total_mb: u64, available_mb: u64) -> bool {
    (total_mb > 0 && total_mb <= 4608) || (available_mb > 0 && available_mb < 1024)
}

#[cfg(windows)]
fn memory_mb() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: MEMORYSTATUSEX is plain data; dwLength must be set before the call.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) != 0 {
            (status.ullTotalPhys / (1024 * 1024), status.ullAvailPhys / (1024 * 1024))
        } else {
            (0, 0)
        }
    }
}

#[cfg(not(windows))]
fn memory_mb() -> (u64, u64) {
    (0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_resource_thresholds() {
        assert!(recommend_low_resource(4096, 2000));
        assert!(!recommend_low_resource(8192, 3000));
        assert!(recommend_low_resource(8192, 700));
        assert!(!recommend_low_resource(0, 0));
    }

    #[test]
    fn reads_memory_on_windows() {
        let info = system_info();
        #[cfg(windows)]
        assert!(info.total_memory_mb > 0);
        assert!(info.logical_cpus >= 1);
    }
}
