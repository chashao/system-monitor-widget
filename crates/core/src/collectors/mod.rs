//! Real metric collectors. Windows-specific code sits behind `#[cfg(windows)]`;
//! other targets get stubs (or sysinfo-based fallbacks) so the crate builds and
//! tests run anywhere.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::collector::{BrokenCollector, Collector, CollectorError};
use crate::gpu_math::Luid;

pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod latency;
pub mod memory;
pub mod network;

/// Sampler-level settings that collectors need.
#[derive(Debug, Clone)]
pub struct CollectorConfig {
    /// Public latency target (internet health).
    pub latency_target: Ipv4Addr,
    /// Per-probe timeout.
    pub probe_timeout: Duration,
    /// Use a specific GPU instead of the one with the most VRAM.
    pub gpu_adapter: Option<Luid>,
    /// Include removable drives in the disk row.
    pub include_removable: bool,
}

impl Default for CollectorConfig {
    fn default() -> Self {
        Self {
            latency_target: Ipv4Addr::new(1, 1, 1, 1),
            probe_timeout: Duration::from_secs(1),
            gpu_adapter: None,
            include_removable: false,
        }
    }
}

/// State shared between the network and latency collectors: the default
/// gateway of the active physical adapter.
#[derive(Debug, Clone, Default)]
pub struct NetContext {
    gateway: Arc<Mutex<Option<Ipv4Addr>>>,
}

impl NetContext {
    pub fn gateway(&self) -> Option<Ipv4Addr> {
        *self.gateway.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn set_gateway(&self, gw: Option<Ipv4Addr>) {
        *self.gateway.lock().unwrap_or_else(|e| e.into_inner()) = gw;
    }
}

fn or_broken<C: Collector>(
    name: &'static str,
    interval: Duration,
    built: Result<C, CollectorError>,
) -> Box<dyn Collector> {
    match built {
        Ok(c) => Box::new(c),
        Err(e) => Box::new(BrokenCollector::new(name, interval, e)),
    }
}

/// The six real collectors, in display order.
pub fn default_set(cfg: &CollectorConfig) -> Vec<Box<dyn Collector>> {
    let ctx = NetContext::default();
    vec![
        or_broken("cpu", cpu::INTERVAL, cpu::CpuCollector::new()),
        or_broken(
            "gpu",
            gpu::INTERVAL,
            gpu::GpuCollector::new(cfg.gpu_adapter),
        ),
        or_broken("ram", memory::INTERVAL, memory::MemoryCollector::new()),
        or_broken(
            "net",
            network::INTERVAL,
            network::NetworkCollector::system(ctx.clone()),
        ),
        Box::new(latency::LatencyCollector::system(
            ctx,
            cfg.latency_target,
            cfg.probe_timeout,
        )),
        or_broken(
            "disks",
            disk::INTERVAL,
            disk::DiskCollector::new(cfg.include_removable),
        ),
    ]
}

pub(crate) fn sysinfo_err(e: sysinfo::Error) -> CollectorError {
    match e {
        sysinfo::Error::Unsupported => CollectorError::Unavailable("unsupported platform".into()),
        other => CollectorError::Failed(other.to_string()),
    }
}
