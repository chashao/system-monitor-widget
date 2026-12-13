//! Per-collector back-off: after three consecutive failures the retry delay
//! steps 1 s → 5 s → 30 s, and the failure is logged once rather than every tick.

use std::time::Duration;

/// Consecutive failures tolerated at the normal interval.
pub const FAILURES_BEFORE_BACKOFF: u32 = 3;
const STEPS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
];

#[derive(Debug, Clone, Default)]
pub struct Backoff {
    failures: u32,
}

/// What the scheduler should do after recording an outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackoffDecision {
    /// Delay until the collector runs again.
    pub next_in: Duration,
    /// True exactly once per failure streak: when back-off starts.
    pub log_now: bool,
}

impl Backoff {
    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn is_backing_off(&self) -> bool {
        self.failures >= FAILURES_BEFORE_BACKOFF
    }

    pub fn on_success(&mut self, interval: Duration) -> BackoffDecision {
        self.failures = 0;
        BackoffDecision {
            next_in: interval,
            log_now: false,
        }
    }

    pub fn on_failure(&mut self, interval: Duration) -> BackoffDecision {
        self.failures = self.failures.saturating_add(1);
        let next_in = if self.failures < FAILURES_BEFORE_BACKOFF {
            interval
        } else {
            // Failures 3, 4, 5+ → steps 0, 1, 2 (1 s, 5 s, 30 s), never faster than normal.
            let step = (self.failures - FAILURES_BEFORE_BACKOFF).min(STEPS.len() as u32 - 1);
            STEPS[step as usize].max(interval)
        };
        BackoffDecision {
            next_in,
            log_now: self.failures == FAILURES_BEFORE_BACKOFF,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Duration = Duration::from_secs(1);

    #[test]
    fn steps_after_three_failures() {
        let mut b = Backoff::default();
        let delays: Vec<_> = (0..6)
            .map(|_| b.on_failure(ONE).next_in.as_secs())
            .collect();
        assert_eq!(delays, vec![1, 1, 1, 5, 30, 30]);
        assert!(b.is_backing_off());
    }

    #[test]
    fn logs_once_per_streak() {
        let mut b = Backoff::default();
        let logs: Vec<_> = (0..5).map(|_| b.on_failure(ONE).log_now).collect();
        assert_eq!(logs, vec![false, false, true, false, false]);
        b.on_success(ONE);
        let logs: Vec<_> = (0..3).map(|_| b.on_failure(ONE).log_now).collect();
        assert_eq!(logs, vec![false, false, true]);
    }

    #[test]
    fn success_resets() {
        let mut b = Backoff::default();
        for _ in 0..4 {
            b.on_failure(ONE);
        }
        assert_eq!(b.on_success(ONE).next_in, ONE);
        assert_eq!(b.failures(), 0);
        assert_eq!(b.on_failure(ONE).next_in, ONE);
    }

    #[test]
    fn slow_collectors_never_speed_up() {
        let mut b = Backoff::default();
        let thirty = Duration::from_secs(30);
        for _ in 0..4 {
            assert_eq!(b.on_failure(thirty).next_in, thirty);
        }
    }
}
