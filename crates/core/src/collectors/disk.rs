//! Fixed volumes: used / total bytes, every 30 s (and on demand after a
//! volume change via `sampler::Command::RefreshNow("disks")`).

use std::time::Duration;

use sysinfo::Disks;

use super::sysinfo_err;
use crate::collector::{Collector, CollectorError, Reading};
use crate::snapshot::DiskSnap;

pub const INTERVAL: Duration = Duration::from_secs(30);

pub struct DiskCollector {
    disks: Disks,
    include_removable: bool,
}

impl DiskCollector {
    pub fn new(include_removable: bool) -> Result<Self, CollectorError> {
        Ok(Self {
            disks: Disks::new().map_err(sysinfo_err)?,
            include_removable,
        })
    }
}

/// Keep fixed volumes with a size, one entry per mount point, sorted by mount.
pub fn to_disk_snaps<I>(volumes: I, include_removable: bool) -> Vec<DiskSnap>
where
    I: IntoIterator<Item = (String, bool, u64, u64)>, // (mount, removable, total, available)
{
    let mut out: Vec<DiskSnap> = volumes
        .into_iter()
        .filter(|(_, removable, total, _)| *total > 0 && (include_removable || !removable))
        .map(|(mount, _, total, avail)| DiskSnap {
            mount,
            used_bytes: total.saturating_sub(avail),
            total_bytes: total,
        })
        .collect();
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out.dedup_by(|a, b| a.mount == b.mount);
    out
}

impl Collector for DiskCollector {
    fn name(&self) -> &'static str {
        "disks"
    }
    fn interval(&self) -> Duration {
        INTERVAL
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        // Re-enumerates volumes (adds new, drops removed) and refreshes sizes.
        self.disks.refresh(true);
        let snaps = to_disk_snaps(
            self.disks.iter().map(|d| {
                (
                    d.mount_point().to_string_lossy().into_owned(),
                    d.is_removable(),
                    d.total_space(),
                    d.available_space(),
                )
            }),
            self.include_removable,
        );
        Ok(Reading::Disks(snaps))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_sorts() {
        let v = vec![
            ("D:\\".to_string(), false, 100, 40),
            ("C:\\".to_string(), false, 1000, 388),
            ("E:\\".to_string(), true, 64, 60),
            ("Z:\\".to_string(), false, 0, 0),
            ("C:\\".to_string(), false, 1000, 388),
        ];
        let s = to_disk_snaps(v.clone(), false);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].mount, "C:\\");
        assert_eq!(s[0].used_bytes, 612);
        assert_eq!(s[1].used_bytes, 60);
        assert_eq!(to_disk_snaps(v, true).len(), 3);
    }

    #[test]
    fn real_disks_do_not_error() {
        let mut c = DiskCollector::new(false).unwrap();
        assert!(matches!(c.collect(), Ok(Reading::Disks(_))));
    }
}
