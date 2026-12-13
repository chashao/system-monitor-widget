//! One tokio interval drives every collector. Each tick the sampler starts the
//! collectors that are due on blocking threads, waits a short budget for them,
//! merges whatever finished into the snapshot and emits it. A slow collector
//! (an ICMP probe waiting on its timeout) simply lands on a later tick; it never
//! stalls the loop.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::backoff::Backoff;
use crate::collector::{apply_reading, clear_metric, Collector, CollectorError, Reading};
use crate::snapshot::Snapshot;

type Outcome = (Box<dyn Collector>, Result<Reading, CollectorError>);

enum SlotState {
    Idle(Box<dyn Collector>),
    /// Running on a blocking thread since the given instant.
    Running(JoinHandle<Outcome>, Instant),
    /// The collector panicked; it is gone for good.
    Dead,
}

struct Slot {
    name: &'static str,
    interval: Duration,
    next_due: Instant,
    backoff: Backoff,
    state: SlotState,
}

/// Runtime commands, e.g. from the UI or a WM_DEVICECHANGE hook.
#[derive(Debug, Clone)]
pub enum Command {
    /// Run the named collector on the next tick (e.g. `disks` on volume change).
    RefreshNow(&'static str),
    /// Change the tick period (e.g. 5 s while the widget is hidden).
    SetPeriod(Duration),
}

pub struct Sampler {
    slots: Vec<Slot>,
    snapshot: Snapshot,
    /// How long a tick waits for collectors started on that tick.
    harvest_budget: Duration,
}

/// Default time a tick waits for its collectors before emitting.
pub const DEFAULT_HARVEST_BUDGET: Duration = Duration::from_millis(250);
/// A collector due within this window of the tick runs on this tick, so timer
/// jitter never makes a 1 s collector skip a 1 s tick.
const DUE_TOLERANCE: Duration = Duration::from_millis(100);

impl Sampler {
    pub fn new(collectors: Vec<Box<dyn Collector>>) -> Self {
        let now = Instant::now();
        let slots = collectors
            .into_iter()
            .map(|c| Slot {
                name: c.name(),
                interval: c.interval(),
                next_due: now,
                backoff: Backoff::default(),
                state: SlotState::Idle(c),
            })
            .collect();
        Self {
            slots,
            snapshot: Snapshot::default(),
            harvest_budget: DEFAULT_HARVEST_BUDGET,
        }
    }

    pub fn with_harvest_budget(mut self, budget: Duration) -> Self {
        self.harvest_budget = budget;
        self
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn refresh_now(&mut self, name: &str) {
        let now = Instant::now();
        for s in self.slots.iter_mut().filter(|s| s.name == name) {
            s.next_due = now;
        }
    }

    /// `started` is when the collector run began; the next run is scheduled
    /// relative to it so collection time does not cause drift.
    fn record(&mut self, idx: usize, result: Result<Reading, CollectorError>, started: Instant) {
        let now = started;
        let slot = &mut self.slots[idx];
        let name = slot.name;
        match result {
            Ok(reading) => {
                let d = slot.backoff.on_success(slot.interval);
                slot.next_due = now + d.next_in;
                self.snapshot.errors.remove(name);
                apply_reading(&mut self.snapshot, reading);
            }
            Err(CollectorError::WarmingUp) => {
                slot.next_due = now + slot.interval;
            }
            Err(err) => {
                let d = slot.backoff.on_failure(slot.interval);
                slot.next_due = now + d.next_in;
                if d.log_now {
                    tracing::warn!(collector = name, error = %err, "collector failing; backing off");
                } else {
                    tracing::debug!(collector = name, error = %err, "collector failed");
                }
                clear_metric(&mut self.snapshot, name);
                self.snapshot
                    .errors
                    .insert(name.to_string(), err.to_string());
            }
        }
    }

    fn stamp(&mut self) -> Snapshot {
        self.snapshot.ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.snapshot.clone()
    }

    /// Run every due collector inline on the current thread. Used by tests and
    /// simple tools; the widget uses [`Sampler::tick`].
    pub fn tick_blocking(&mut self, now: Instant) -> Snapshot {
        for idx in 0..self.slots.len() {
            if self.slots[idx].next_due > now {
                continue;
            }
            if let SlotState::Idle(c) = &mut self.slots[idx].state {
                let result = c.collect();
                self.record(idx, result, now);
            }
        }
        self.stamp()
    }

    /// Merge the result of a finished (or, with a deadline, soon-finishing) job.
    async fn harvest(&mut self, idx: usize, deadline: Option<tokio::time::Instant>) {
        let SlotState::Running(handle, started) = &mut self.slots[idx].state else {
            return;
        };
        let started = *started;
        let joined = if handle.is_finished() {
            Some(handle.await)
        } else if let Some(deadline) = deadline {
            tokio::time::timeout_at(deadline, handle).await.ok()
        } else {
            None
        };
        match joined {
            None => {} // still running; harvested on a later tick
            Some(Ok((collector, result))) => {
                self.slots[idx].state = SlotState::Idle(collector);
                self.record(idx, result, started);
            }
            Some(Err(join_err)) => {
                let name = self.slots[idx].name;
                tracing::error!(collector = name, error = %join_err, "collector panicked");
                self.slots[idx].state = SlotState::Dead;
                clear_metric(&mut self.snapshot, name);
                self.snapshot
                    .errors
                    .insert(name.to_string(), "collector crashed".to_string());
            }
        }
    }

    /// Merge jobs that finished since the last tick, start due collectors on
    /// blocking threads, wait up to the harvest budget, and return the snapshot.
    pub async fn tick(&mut self) -> Snapshot {
        for idx in 0..self.slots.len() {
            self.harvest(idx, None).await;
        }

        let now = Instant::now();
        for slot in &mut self.slots {
            if slot.next_due > now + DUE_TOLERANCE || !matches!(slot.state, SlotState::Idle(_)) {
                continue;
            }
            let SlotState::Idle(mut c) = std::mem::replace(&mut slot.state, SlotState::Dead) else {
                unreachable!()
            };
            slot.state = SlotState::Running(
                tokio::task::spawn_blocking(move || {
                    let r = c.collect();
                    (c, r)
                }),
                now,
            );
        }

        let deadline = tokio::time::Instant::now() + self.harvest_budget;
        for idx in 0..self.slots.len() {
            self.harvest(idx, Some(deadline)).await;
        }
        self.stamp()
    }

    /// Tick forever at `period`, calling `emit` with every snapshot. Commands
    /// (if a receiver is given) adjust the loop at runtime.
    pub async fn run<F>(
        mut self,
        period: Duration,
        mut commands: Option<mpsc::UnboundedReceiver<Command>>,
        mut emit: F,
    ) where
        F: FnMut(&Snapshot) + Send,
    {
        let mut interval = tokio::time::interval(period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    let snap = self.tick().await;
                    emit(&snap);
                }
                Some(cmd) = async {
                    match commands.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending().await,
                    }
                } => match cmd {
                    Command::RefreshNow(name) => self.refresh_now(name),
                    Command::SetPeriod(p) => {
                        interval = tokio::time::interval(p);
                        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{ScriptedCollector, SlowCollector};
    use crate::snapshot::CpuSnap;

    fn cpu(total: f32) -> Result<Reading, CollectorError> {
        Ok(Reading::Cpu(CpuSnap {
            total,
            cores: vec![total],
        }))
    }

    #[test]
    fn warming_up_is_not_an_error() {
        let c = ScriptedCollector::new(
            "cpu",
            Duration::from_secs(1),
            vec![Err(CollectorError::WarmingUp), cpu(10.0)],
        );
        let mut s = Sampler::new(vec![Box::new(c)]);
        let t0 = Instant::now();
        let snap = s.tick_blocking(t0);
        assert!(snap.cpu.is_none());
        assert!(snap.errors.is_empty());
        let snap = s.tick_blocking(t0 + Duration::from_secs(1));
        assert_eq!(snap.cpu.unwrap().total, 10.0);
    }

    #[test]
    fn failure_degrades_only_its_row() {
        let ok = ScriptedCollector::new("cpu", Duration::from_secs(1), vec![cpu(5.0)]);
        let bad = ScriptedCollector::new(
            "gpu",
            Duration::from_secs(1),
            vec![Err(CollectorError::Unavailable("no WDDM 2".into()))],
        );
        let mut s = Sampler::new(vec![Box::new(ok), Box::new(bad)]);
        let snap = s.tick_blocking(Instant::now());
        assert_eq!(snap.cpu.as_ref().unwrap().total, 5.0);
        assert!(snap.gpu.is_none());
        assert_eq!(snap.errors["gpu"], "Not available: no WDDM 2");
        assert!(!snap.errors.contains_key("cpu"));
    }

    #[test]
    fn backs_off_after_three_failures_and_recovers() {
        let mut script: Vec<_> = (0..5)
            .map(|_| Err(CollectorError::Failed("boom".into())))
            .collect();
        script.push(cpu(42.0));
        let c = ScriptedCollector::new("cpu", Duration::from_secs(1), script);
        let calls = c.calls();
        let mut s = Sampler::new(vec![Box::new(c)]);
        let t0 = Instant::now();
        // Ticks every second for 12 s.
        for i in 0..=12 {
            s.tick_blocking(t0 + Duration::from_secs(i));
        }
        // Failures 1-3 retry at 1 s (t=0,1,2,3); the 4th backs off 5 s (t=8);
        // the 5th backs off 30 s (next at t=38).
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 5);
        assert_eq!(s.snapshot().errors["cpu"], "boom");
        let snap = s.tick_blocking(t0 + Duration::from_secs(37));
        assert!(snap.cpu.is_none());
        let snap = s.tick_blocking(t0 + Duration::from_secs(38));
        assert_eq!(snap.cpu.unwrap().total, 42.0);
        assert!(snap.errors.is_empty());
    }

    #[test]
    fn slow_collectors_skip_ticks() {
        let c = ScriptedCollector::new(
            "disks",
            Duration::from_secs(30),
            vec![Ok(Reading::Disks(vec![])), Ok(Reading::Disks(vec![]))],
        );
        let calls = c.calls();
        let mut s = Sampler::new(vec![Box::new(c)]);
        let t0 = Instant::now();
        for i in 0..30 {
            s.tick_blocking(t0 + Duration::from_secs(i));
        }
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        s.refresh_now("disks");
        s.tick_blocking(Instant::now());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn slow_collector_does_not_stall_tick() {
        let slow = SlowCollector::new(Duration::from_millis(600));
        let fast = ScriptedCollector::new("cpu", Duration::from_secs(1), vec![cpu(1.0)]);
        let mut s = Sampler::new(vec![Box::new(slow), Box::new(fast)])
            .with_harvest_budget(Duration::from_millis(100));
        let started = Instant::now();
        let snap = s.tick().await;
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(snap.cpu.is_some());
        assert!(snap.latency.is_none());
        tokio::time::sleep(Duration::from_millis(700)).await;
        let snap = s.tick().await;
        assert!(snap.latency.is_some());
    }
}
