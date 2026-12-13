//! Fake collectors: scripted ones for tests, and a plausible "demo" set so the
//! UI and CLI can be exercised without real hardware (or off Windows).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::collector::{Collector, CollectorError, Reading};
use crate::rtt::ProbeMethod;
use crate::snapshot::{CpuSnap, DiskSnap, GpuSnap, LatencySnap, NetSnap, ProbeStatsSnap, RamSnap};

/// Returns scripted results in order, then repeats the last one.
pub struct ScriptedCollector {
    name: &'static str,
    interval: Duration,
    script: VecDeque<Result<Reading, CollectorError>>,
    last: Option<Result<Reading, CollectorError>>,
    calls: Arc<AtomicUsize>,
}

impl ScriptedCollector {
    pub fn new(
        name: &'static str,
        interval: Duration,
        script: Vec<Result<Reading, CollectorError>>,
    ) -> Self {
        Self {
            name,
            interval,
            script: script.into(),
            last: None,
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Shared call counter for assertions.
    pub fn calls(&self) -> Arc<AtomicUsize> {
        self.calls.clone()
    }
}

impl Collector for ScriptedCollector {
    fn name(&self) -> &'static str {
        self.name
    }
    fn interval(&self) -> Duration {
        self.interval
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(next) = self.script.pop_front() {
            self.last = Some(next);
        }
        self.last
            .clone()
            .unwrap_or_else(|| Err(CollectorError::Failed("empty script".into())))
    }
}

/// Blocks for a fixed time, then returns a latency reading (tests the sampler's
/// "don't stall the tick" behaviour).
pub struct SlowCollector {
    delay: Duration,
}

impl SlowCollector {
    pub fn new(delay: Duration) -> Self {
        Self { delay }
    }
}

impl Collector for SlowCollector {
    fn name(&self) -> &'static str {
        "latency"
    }
    fn interval(&self) -> Duration {
        Duration::from_secs(2)
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        std::thread::sleep(self.delay);
        Ok(Reading::Latency(LatencySnap {
            method: ProbeMethod::Icmp,
            gateway: None,
            internet: None,
        }))
    }
}

/// Tiny deterministic PRNG (xorshift) so demo data needs no extra crates.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn next_f64(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Random walk step clamped to [lo, hi].
    fn walk(&mut self, v: f64, step: f64, lo: f64, hi: f64) -> f64 {
        (v + (self.next_f64() * 2.0 - 1.0) * step).clamp(lo, hi)
    }
}

/// Plausible random-walk data for every metric (`sampler-cli --fake`, UI work).
pub struct DemoCollector {
    kind: &'static str,
    rng: Rng,
    level: f64,
}

impl DemoCollector {
    pub fn set() -> Vec<Box<dyn Collector>> {
        ["cpu", "gpu", "ram", "net", "latency", "disks"]
            .iter()
            .enumerate()
            .map(|(i, k)| {
                Box::new(DemoCollector {
                    kind: k,
                    rng: Rng(0x9E37_79B9_7F4A_7C15 ^ (i as u64 + 1)),
                    level: 30.0,
                }) as Box<dyn Collector>
            })
            .collect()
    }
}

impl Collector for DemoCollector {
    fn name(&self) -> &'static str {
        self.kind
    }
    fn interval(&self) -> Duration {
        match self.kind {
            "latency" => Duration::from_secs(2),
            "disks" => Duration::from_secs(30),
            _ => Duration::from_secs(1),
        }
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        self.level = self.rng.walk(self.level, 8.0, 1.0, 99.0);
        let l = self.level;
        const GIB: u64 = 1 << 30;
        Ok(match self.kind {
            "cpu" => {
                let total = l as f32;
                let cores = (0..8)
                    .map(|_| self.rng.walk(l, 20.0, 0.0, 100.0) as f32)
                    .collect();
                Reading::Cpu(CpuSnap { total, cores })
            }
            "gpu" => Reading::Gpu(GpuSnap {
                util_pct: l / 2.0,
                engine: "3D".into(),
                vram_used_bytes: (l / 100.0 * 12.0 * GIB as f64) as u64,
                vram_total_bytes: 12 * GIB,
                name: "Demo GPU".into(),
            }),
            "ram" => Reading::Ram(RamSnap {
                used_bytes: ((0.3 + l / 200.0) * 32.0 * GIB as f64) as u64,
                total_bytes: 32 * GIB,
                commit_used: Some(((0.4 + l / 200.0) * 37.0 * GIB as f64) as u64),
                commit_limit: Some(37 * GIB),
            }),
            "net" => {
                let rx = l * 60_000.0;
                let tx = l * 4_000.0;
                Reading::Net(NetSnap {
                    adapter: Some("Demo Ethernet".into()),
                    rx_bps: rx,
                    tx_bps: tx,
                    rx_bps_raw: rx * (0.8 + self.rng.next_f64() * 0.4),
                    tx_bps_raw: tx * (0.8 + self.rng.next_f64() * 0.4),
                    online: true,
                })
            }
            "latency" => Reading::Latency(LatencySnap {
                method: ProbeMethod::Icmp,
                gateway: Some(ProbeStatsSnap {
                    target: "192.168.1.1".into(),
                    method: Some(ProbeMethod::Icmp),
                    median_ms: Some(1.0 + l / 50.0),
                    jitter_ms: Some(0.5),
                    loss_pct: 0.0,
                }),
                internet: Some(ProbeStatsSnap {
                    target: "1.1.1.1".into(),
                    method: Some(ProbeMethod::Icmp),
                    median_ms: Some(8.0 + l),
                    jitter_ms: Some(l / 10.0),
                    loss_pct: if l > 90.0 { 3.3 } else { 0.0 },
                }),
            }),
            _ => Reading::Disks(vec![
                DiskSnap {
                    mount: "C:\\".into(),
                    used_bytes: 612_000_000_000,
                    total_bytes: 1_000_000_000_000,
                },
                DiskSnap {
                    mount: "D:\\".into(),
                    used_bytes: 1_200_000_000_000,
                    total_bytes: 2_000_000_000_000,
                },
            ]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_set_covers_all_rows() {
        let mut s = crate::sampler::Sampler::new(DemoCollector::set());
        let snap = s.tick_blocking(std::time::Instant::now());
        assert!(snap.cpu.is_some() && snap.gpu.is_some() && snap.ram.is_some());
        assert!(snap.net.is_some() && snap.latency.is_some() && snap.disks.is_some());
        assert!(snap.errors.is_empty());
    }

    #[test]
    fn scripted_repeats_last() {
        let mut c = ScriptedCollector::new(
            "cpu",
            Duration::from_secs(1),
            vec![Err(CollectorError::WarmingUp)],
        );
        assert_eq!(c.collect(), Err(CollectorError::WarmingUp));
        assert_eq!(c.collect(), Err(CollectorError::WarmingUp));
        assert_eq!(c.calls().load(Ordering::SeqCst), 2);
    }
}
