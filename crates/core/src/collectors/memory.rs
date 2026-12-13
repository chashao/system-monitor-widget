//! Physical memory in use (total − available, Task Manager's "In use") and,
//! on Windows, commit charge from GlobalMemoryStatusEx.

use std::time::Duration;

use sysinfo::{MemoryRefreshKind, RefreshKind, System};

use super::sysinfo_err;
use crate::collector::{Collector, CollectorError, Reading};
use crate::snapshot::RamSnap;

pub const INTERVAL: Duration = Duration::from_secs(1);

pub struct MemoryCollector {
    sys: System,
}

impl MemoryCollector {
    pub fn new() -> Result<Self, CollectorError> {
        let sys = System::new_with_specifics(
            RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
        )
        .map_err(sysinfo_err)?;
        Ok(Self { sys })
    }
}

impl Collector for MemoryCollector {
    fn name(&self) -> &'static str {
        "ram"
    }
    fn interval(&self) -> Duration {
        INTERVAL
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        self.sys
            .refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        let total = self.sys.total_memory();
        if total == 0 {
            return Err(CollectorError::Failed("total memory reported as 0".into()));
        }
        let used = total.saturating_sub(self.sys.available_memory());
        let (commit_used, commit_limit) = match commit_charge() {
            Some((u, l)) => (Some(u), Some(l)),
            None => (None, None),
        };
        Ok(Reading::Ram(RamSnap {
            used_bytes: used,
            total_bytes: total,
            commit_used,
            commit_limit,
        }))
    }
}

/// (commit used, commit limit) in bytes.
#[cfg(windows)]
fn commit_charge() -> Option<(u64, u64)> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `m` is a properly sized, initialised MEMORYSTATUSEX.
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some((
        m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile),
        m.ullTotalPageFile,
    ))
}

#[cfg(not(windows))]
fn commit_charge() -> Option<(u64, u64)> {
    None
}
