//! CPU usage via sysinfo: total and per-core "% Processor Time".

use std::time::Duration;

use sysinfo::{CpuRefreshKind, RefreshKind, System};

use super::sysinfo_err;
use crate::collector::{Collector, CollectorError, Reading};
use crate::snapshot::CpuSnap;

pub const INTERVAL: Duration = Duration::from_secs(1);

pub struct CpuCollector {
    sys: System,
    primed: bool,
}

impl CpuCollector {
    pub fn new() -> Result<Self, CollectorError> {
        let sys = System::new_with_specifics(
            RefreshKind::nothing().with_cpu(CpuRefreshKind::nothing().with_usage()),
        )
        .map_err(sysinfo_err)?;
        Ok(Self { sys, primed: false })
    }
}

impl Collector for CpuCollector {
    fn name(&self) -> &'static str {
        "cpu"
    }
    fn interval(&self) -> Duration {
        INTERVAL
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        self.sys.refresh_cpu_usage();
        // Usage needs two samples; the first reading after start is discarded.
        if !self.primed {
            self.primed = true;
            return Err(CollectorError::WarmingUp);
        }
        let cores: Vec<f32> = self.sys.cpus().iter().map(|c| c.usage()).collect();
        if cores.is_empty() {
            return Err(CollectorError::Failed("no CPUs reported".into()));
        }
        Ok(Reading::Cpu(CpuSnap {
            total: self.sys.global_cpu_usage(),
            cores,
        }))
    }
}
