//! The `Collector` trait every metric source implements, and the readings it returns.

use std::time::Duration;

use thiserror::Error;

use crate::snapshot::{CpuSnap, DiskSnap, GpuSnap, LatencySnap, NetSnap, RamSnap, Snapshot};

/// One collector's contribution to a snapshot.
#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    Cpu(CpuSnap),
    Gpu(GpuSnap),
    Ram(RamSnap),
    Net(NetSnap),
    Latency(LatencySnap),
    Disks(Vec<DiskSnap>),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CollectorError {
    /// Needs another sample before it can report (e.g. CPU usage needs two).
    /// Not a failure: no error is shown and no back-off is applied.
    #[error("warming up")]
    WarmingUp,
    /// The metric cannot be read on this machine (missing counters, wrong OS).
    #[error("Not available: {0}")]
    Unavailable(String),
    /// A transient read failure.
    #[error("{0}")]
    Failed(String),
}

/// A metric source polled by the [`crate::sampler::Sampler`].
///
/// `collect` is called from a blocking thread (`spawn_blocking`), so it may
/// block briefly (ICMP probes wait up to their 1 s timeout).
pub trait Collector: Send + 'static {
    /// Key used in `Snapshot::errors`: `cpu`, `gpu`, `ram`, `net`, `latency`, `disks`.
    fn name(&self) -> &'static str;
    /// Normal polling interval.
    fn interval(&self) -> Duration;
    fn collect(&mut self) -> Result<Reading, CollectorError>;
}

/// Write a reading into the snapshot.
pub fn apply_reading(snapshot: &mut Snapshot, reading: Reading) {
    match reading {
        Reading::Cpu(v) => snapshot.cpu = Some(v),
        Reading::Gpu(v) => snapshot.gpu = Some(v),
        Reading::Ram(v) => snapshot.ram = Some(v),
        Reading::Net(v) => snapshot.net = Some(v),
        Reading::Latency(v) => snapshot.latency = Some(v),
        Reading::Disks(v) => snapshot.disks = Some(v),
    }
}

/// Clear the row of a failed collector so only that row shows as degraded.
pub fn clear_metric(snapshot: &mut Snapshot, name: &str) {
    match name {
        "cpu" => snapshot.cpu = None,
        "gpu" => snapshot.gpu = None,
        "ram" => snapshot.ram = None,
        "net" => snapshot.net = None,
        "latency" => snapshot.latency = None,
        "disks" => snapshot.disks = None,
        _ => {}
    }
}

/// A collector that could not be constructed; it reports the construction error.
pub struct BrokenCollector {
    name: &'static str,
    interval: Duration,
    error: CollectorError,
}

impl BrokenCollector {
    pub fn new(name: &'static str, interval: Duration, error: CollectorError) -> Self {
        Self {
            name,
            interval,
            error,
        }
    }
}

impl Collector for BrokenCollector {
    fn name(&self) -> &'static str {
        self.name
    }
    fn interval(&self) -> Duration {
        self.interval
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        Err(self.error.clone())
    }
}
