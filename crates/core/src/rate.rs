//! Throughput math: Δbytes / Δt over a monotonic clock, with counter-reset handling,
//! and a small exponential moving average for headline numbers.

use std::time::Instant;

/// Turns a monotonically increasing byte counter into a per-second rate.
///
/// * The first sample only sets the baseline and yields `None`.
/// * Elapsed time comes from [`Instant`], not the nominal tick length.
/// * If the counter goes backwards (adapter reset, counter wrap) the sample is
///   dropped (`None`) and becomes the new baseline, so no spike is shown.
#[derive(Debug, Default, Clone)]
pub struct CounterRate {
    last: Option<(u64, Instant)>,
}

impl CounterRate {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed the current counter value observed at `now`; returns units per second.
    pub fn update(&mut self, value: u64, now: Instant) -> Option<f64> {
        let prev = self.last.replace((value, now));
        let (prev_value, prev_at) = prev?;
        rate_per_sec(prev_value, prev_at, value, now)
    }

    /// Forget the baseline (for example after the active adapter changed).
    pub fn reset(&mut self) {
        self.last = None;
    }
}

/// Pure rate calculation between two counter readings.
///
/// Returns `None` when time did not advance or the counter went backwards.
pub fn rate_per_sec(prev: u64, prev_at: Instant, cur: u64, cur_at: Instant) -> Option<f64> {
    let dt = cur_at.checked_duration_since(prev_at)?.as_secs_f64();
    if dt <= 0.0 || cur < prev {
        return None;
    }
    Some((cur - prev) as f64 / dt)
}

/// Exponential moving average. `Ema::with_samples(3)` gives the doc's
/// "3-sample EMA" (alpha = 2 / (N + 1) = 0.5).
#[derive(Debug, Clone)]
pub struct Ema {
    alpha: f64,
    value: Option<f64>,
}

impl Ema {
    pub fn with_samples(n: u32) -> Self {
        let n = n.max(1) as f64;
        Self {
            alpha: 2.0 / (n + 1.0),
            value: None,
        }
    }

    /// Add a sample and return the smoothed value. The first sample seeds the average.
    pub fn update(&mut self, sample: f64) -> f64 {
        let next = match self.value {
            None => sample,
            Some(v) => v + self.alpha * (sample - v),
        };
        self.value = Some(next);
        next
    }

    pub fn value(&self) -> Option<f64> {
        self.value
    }

    pub fn reset(&mut self) {
        self.value = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn first_sample_is_baseline_only() {
        let mut r = CounterRate::new();
        assert_eq!(r.update(1_000, Instant::now()), None);
    }

    #[test]
    fn uses_real_elapsed_time() {
        let t0 = Instant::now();
        let mut r = CounterRate::new();
        r.update(1_000, t0);
        // 3_000 bytes over 1.5 s (a late tick) is 2_000 B/s, not 3_000.
        let rate = r.update(4_000, t0 + Duration::from_millis(1500)).unwrap();
        assert!((rate - 2_000.0).abs() < 1e-9);
    }

    #[test]
    fn negative_delta_is_dropped_and_rebaselined() {
        let t0 = Instant::now();
        let mut r = CounterRate::new();
        r.update(10_000, t0);
        assert_eq!(r.update(500, t0 + Duration::from_secs(1)), None);
        let rate = r.update(1_500, t0 + Duration::from_secs(2)).unwrap();
        assert!((rate - 1_000.0).abs() < 1e-9);
    }

    #[test]
    fn zero_elapsed_time_yields_none() {
        let t0 = Instant::now();
        assert_eq!(rate_per_sec(0, t0, 100, t0), None);
    }

    #[test]
    fn reset_forgets_baseline() {
        let t0 = Instant::now();
        let mut r = CounterRate::new();
        r.update(0, t0);
        r.reset();
        assert_eq!(r.update(100, t0 + Duration::from_secs(1)), None);
    }

    #[test]
    fn ema_three_samples() {
        let mut e = Ema::with_samples(3);
        assert_eq!(e.update(10.0), 10.0);
        assert_eq!(e.update(20.0), 15.0);
        assert_eq!(e.update(20.0), 17.5);
        e.reset();
        assert_eq!(e.value(), None);
    }
}
