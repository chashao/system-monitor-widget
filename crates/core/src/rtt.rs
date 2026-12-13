//! Rolling latency window: median RTT, jitter and loss over the last N probes,
//! plus the ICMP → TCP fallback state machine.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// Default window length from the design doc (last 30 probes).
pub const DEFAULT_WINDOW: usize = 30;

/// Ring buffer of probe outcomes. `Some(ms)` is a reply, `None` a timeout / loss.
#[derive(Debug, Clone)]
pub struct RttWindow {
    cap: usize,
    probes: VecDeque<Option<f64>>,
}

/// Derived statistics over an [`RttWindow`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RttStats {
    /// Median of successful round trips; `None` when every probe in the window was lost.
    pub median_ms: Option<f64>,
    /// Mean absolute difference between consecutive successful RTTs.
    pub jitter_ms: Option<f64>,
    /// Timeouts ÷ probes × 100.
    pub loss_pct: f64,
    pub probes: usize,
}

impl RttWindow {
    pub fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            cap,
            probes: VecDeque::with_capacity(cap),
        }
    }

    pub fn push(&mut self, rtt_ms: Option<f64>) {
        if self.probes.len() == self.cap {
            self.probes.pop_front();
        }
        self.probes.push_back(rtt_ms);
    }

    pub fn len(&self) -> usize {
        self.probes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.probes.is_empty()
    }

    pub fn clear(&mut self) {
        self.probes.clear();
    }

    /// `None` until at least one probe has been recorded.
    pub fn stats(&self) -> Option<RttStats> {
        if self.probes.is_empty() {
            return None;
        }
        let ok: Vec<f64> = self.probes.iter().flatten().copied().collect();
        let lost = self.probes.len() - ok.len();
        Some(RttStats {
            median_ms: median(&ok),
            jitter_ms: jitter(&ok),
            loss_pct: lost as f64 * 100.0 / self.probes.len() as f64,
            probes: self.probes.len(),
        })
    }
}

impl Default for RttWindow {
    fn default() -> Self {
        Self::new(DEFAULT_WINDOW)
    }
}

/// Median of a slice (mean of the two middle values for even lengths).
pub fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let mid = v.len() / 2;
    Some(if v.len().is_multiple_of(2) {
        (v[mid - 1] + v[mid]) / 2.0
    } else {
        v[mid]
    })
}

/// Mean absolute difference between consecutive values; `None` with fewer than two.
pub fn jitter(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let sum: f64 = values.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
    Some(sum / (values.len() - 1) as f64)
}

/// How a target is currently being probed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeMethod {
    Icmp,
    Tcp,
}

/// "Auto" probe-method policy: ICMP first; after `fail_threshold` consecutive ICMP
/// losses, try TCP 443. If TCP gets through, stay on TCP for `tcp_hold` probes and
/// then give ICMP another chance.
#[derive(Debug, Clone)]
pub struct MethodSelector {
    current: ProbeMethod,
    icmp_failures: u32,
    tcp_probes_left: u32,
    fail_threshold: u32,
    tcp_hold: u32,
}

impl Default for MethodSelector {
    fn default() -> Self {
        // 3 lost ICMP probes (6 s) → try TCP; re-try ICMP after 150 probes (5 min).
        Self::new(3, 150)
    }
}

impl MethodSelector {
    pub fn new(fail_threshold: u32, tcp_hold: u32) -> Self {
        Self {
            current: ProbeMethod::Icmp,
            icmp_failures: 0,
            tcp_probes_left: 0,
            fail_threshold: fail_threshold.max(1),
            tcp_hold: tcp_hold.max(1),
        }
    }

    pub fn current(&self) -> ProbeMethod {
        self.current
    }

    /// Record the result of an ICMP probe. Returns `true` if the caller should
    /// immediately try a TCP probe because ICMP looks blocked.
    pub fn record_icmp(&mut self, success: bool) -> bool {
        if success {
            self.icmp_failures = 0;
            return false;
        }
        self.icmp_failures += 1;
        self.icmp_failures >= self.fail_threshold
    }

    /// Record a TCP probe made after ICMP looked blocked, or while on TCP.
    pub fn record_tcp(&mut self, success: bool) {
        match self.current {
            ProbeMethod::Icmp => {
                if success {
                    self.current = ProbeMethod::Tcp;
                    self.tcp_probes_left = self.tcp_hold;
                }
                // Both failed: the host is just unreachable; keep counting on ICMP.
            }
            ProbeMethod::Tcp => {
                self.tcp_probes_left = self.tcp_probes_left.saturating_sub(1);
                if self.tcp_probes_left == 0 {
                    self.current = ProbeMethod::Icmp;
                    self.icmp_failures = 0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_window_has_no_stats() {
        assert_eq!(RttWindow::default().stats(), None);
    }

    #[test]
    fn median_odd_and_even() {
        assert_eq!(median(&[5.0, 1.0, 3.0]), Some(3.0));
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(median(&[]), None);
    }

    #[test]
    fn jitter_is_mean_abs_consecutive_difference() {
        assert_eq!(
            jitter(&[10.0, 12.0, 11.0, 15.0]),
            Some((2.0 + 1.0 + 4.0) / 3.0)
        );
        assert_eq!(jitter(&[10.0]), None);
    }

    #[test]
    fn loss_and_stats_over_window() {
        let mut w = RttWindow::new(4);
        for p in [Some(10.0), None, Some(14.0), Some(12.0)] {
            w.push(p);
        }
        let s = w.stats().unwrap();
        assert_eq!(s.loss_pct, 25.0);
        assert_eq!(s.median_ms, Some(12.0));
        assert_eq!(s.jitter_ms, Some(3.0)); // |14-10| + |12-14| over 2
        assert_eq!(s.probes, 4);
    }

    #[test]
    fn window_evicts_oldest() {
        let mut w = RttWindow::new(3);
        w.push(None);
        for _ in 0..3 {
            w.push(Some(1.0));
        }
        assert_eq!(w.len(), 3);
        assert_eq!(w.stats().unwrap().loss_pct, 0.0);
    }

    #[test]
    fn all_lost_is_full_loss_without_median() {
        let mut w = RttWindow::new(30);
        for _ in 0..5 {
            w.push(None);
        }
        let s = w.stats().unwrap();
        assert_eq!(s.loss_pct, 100.0);
        assert_eq!(s.median_ms, None);
        assert_eq!(s.jitter_ms, None);
    }

    #[test]
    fn selector_falls_back_to_tcp_and_returns() {
        let mut m = MethodSelector::new(3, 2);
        assert!(!m.record_icmp(false));
        assert!(!m.record_icmp(false));
        assert!(m.record_icmp(false));
        m.record_tcp(true);
        assert_eq!(m.current(), ProbeMethod::Tcp);
        m.record_tcp(true);
        assert_eq!(m.current(), ProbeMethod::Tcp);
        m.record_tcp(true);
        assert_eq!(m.current(), ProbeMethod::Icmp);
    }

    #[test]
    fn selector_stays_on_icmp_when_tcp_also_fails() {
        let mut m = MethodSelector::new(1, 5);
        assert!(m.record_icmp(false));
        m.record_tcp(false);
        assert_eq!(m.current(), ProbeMethod::Icmp);
        assert!(!m.record_icmp(true));
    }
}
