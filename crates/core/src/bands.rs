//! Colour banding (green / amber / red) with configurable thresholds.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Band {
    Green,
    Amber,
    Red,
}

/// RAM thresholds: green < amber_pct, amber up to red_pct, red above red_pct
/// or when commit charge exceeds `commit_red_pct` of its limit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RamThresholds {
    pub amber_pct: f64,
    pub red_pct: f64,
    pub commit_red_pct: f64,
}

impl Default for RamThresholds {
    fn default() -> Self {
        Self {
            amber_pct: 75.0,
            red_pct: 90.0,
            commit_red_pct: 90.0,
        }
    }
}

/// Latency thresholds: green < amber_ms, amber up to red_ms, red above red_ms
/// or when loss exceeds `loss_red_pct`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatencyThresholds {
    pub amber_ms: f64,
    pub red_ms: f64,
    pub loss_red_pct: f64,
}

impl Default for LatencyThresholds {
    fn default() -> Self {
        Self {
            amber_ms: 40.0,
            red_ms: 120.0,
            loss_red_pct: 2.0,
        }
    }
}

/// `used_pct` is physical memory in use; `commit_pct` is commit used / limit, if known.
pub fn ram_band(used_pct: f64, commit_pct: Option<f64>, t: &RamThresholds) -> Band {
    if used_pct > t.red_pct || commit_pct.is_some_and(|c| c > t.commit_red_pct) {
        Band::Red
    } else if used_pct >= t.amber_pct {
        Band::Amber
    } else {
        Band::Green
    }
}

/// `median_ms` is `None` when every probe was lost (always red).
pub fn latency_band(median_ms: Option<f64>, loss_pct: f64, t: &LatencyThresholds) -> Band {
    match median_ms {
        None => Band::Red,
        Some(ms) if ms > t.red_ms || loss_pct > t.loss_red_pct => Band::Red,
        Some(ms) if ms >= t.amber_ms => Band::Amber,
        Some(_) => Band::Green,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ram_bands() {
        let t = RamThresholds::default();
        assert_eq!(ram_band(50.0, None, &t), Band::Green);
        assert_eq!(ram_band(74.9, Some(50.0), &t), Band::Green);
        assert_eq!(ram_band(75.0, None, &t), Band::Amber);
        assert_eq!(ram_band(90.0, None, &t), Band::Amber);
        assert_eq!(ram_band(90.1, None, &t), Band::Red);
        assert_eq!(ram_band(40.0, Some(95.0), &t), Band::Red);
    }

    #[test]
    fn latency_bands() {
        let t = LatencyThresholds::default();
        assert_eq!(latency_band(Some(14.0), 0.0, &t), Band::Green);
        assert_eq!(latency_band(Some(40.0), 0.0, &t), Band::Amber);
        assert_eq!(latency_band(Some(120.0), 2.0, &t), Band::Amber);
        assert_eq!(latency_band(Some(121.0), 0.0, &t), Band::Red);
        assert_eq!(latency_band(Some(10.0), 3.3, &t), Band::Red);
        assert_eq!(latency_band(None, 100.0, &t), Band::Red);
    }

    #[test]
    fn custom_thresholds() {
        let t = LatencyThresholds {
            amber_ms: 10.0,
            red_ms: 20.0,
            loss_red_pct: 50.0,
        };
        assert_eq!(latency_band(Some(15.0), 10.0, &t), Band::Amber);
    }
}
