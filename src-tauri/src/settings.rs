//! Widget settings: stored as JSON through tauri-plugin-store and applied to
//! the widget window, autostart and the sampler. TypeScript twin:
//! `ui/src/settings.ts` (keep the two in sync).

use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};
use sysmon_core::bands::{LatencyThresholds, RamThresholds};
use sysmon_core::units::RateUnit;

/// File (in the app data folder) and key the settings are stored under.
pub const STORE_FILE: &str = "settings.json";
pub const STORE_KEY: &str = "settings";
/// Event broadcast to every window after settings change.
pub const CHANGED_EVENT: &str = "settings://changed";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowMode {
    /// Under normal windows, visible on the desktop (HWND_BOTTOM).
    #[default]
    Pinned,
    /// Above every window.
    OnTop,
    /// Ordinary z-order.
    Normal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// IPv4 address probed for internet latency.
    pub latency_target: String,
    pub latency: LatencyThresholds,
    pub ram: RamThresholds,
    pub rate_unit: RateUnit,
    pub window_mode: WindowMode,
    /// Card background opacity, 0.3 to 1.
    pub opacity: f64,
    pub start_on_login: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            latency_target: "1.1.1.1".into(),
            latency: LatencyThresholds::default(),
            ram: RamThresholds::default(),
            rate_unit: RateUnit::Bits,
            window_mode: WindowMode::Pinned,
            opacity: 0.85,
            start_on_login: true,
        }
    }
}

impl Settings {
    /// The parsed latency target. Only valid after [`Settings::validate`].
    pub fn target(&self) -> Ipv4Addr {
        self.latency_target
            .trim()
            .parse()
            .unwrap_or(Ipv4Addr::new(1, 1, 1, 1))
    }

    /// Same rules as `validate` in `ui/src/settings.ts`.
    pub fn validate(&self) -> Result<(), String> {
        if self.latency_target.trim().parse::<Ipv4Addr>().is_err() {
            return Err("Latency target must be an IPv4 address, e.g. 1.1.1.1".into());
        }
        let l = &self.latency;
        if !(l.amber_ms > 0.0 && l.red_ms > l.amber_ms) {
            return Err("Latency red threshold must be above amber, both above 0 ms".into());
        }
        if !(0.0..=100.0).contains(&l.loss_red_pct) {
            return Err("Latency loss threshold must be 0–100%".into());
        }
        let r = &self.ram;
        if !(r.amber_pct > 0.0 && r.red_pct > r.amber_pct && r.red_pct <= 100.0) {
            return Err("Memory red threshold must be above amber, both 1–100%".into());
        }
        if !(r.commit_red_pct > 0.0 && r.commit_red_pct <= 100.0) {
            return Err("Commit threshold must be 1–100%".into());
        }
        if !(0.3..=1.0).contains(&self.opacity) {
            return Err("Opacity must be 30–100%".into());
        }
        Ok(())
    }

    /// Settings read from storage: unknown or invalid content falls back to
    /// the defaults (missing fields are filled in by `serde(default)`).
    pub fn from_stored(value: Option<serde_json::Value>) -> Self {
        let Some(v) = value else {
            return Self::default();
        };
        match serde_json::from_value::<Settings>(v) {
            Ok(s) if s.validate().is_ok() => s,
            Ok(s) => {
                tracing::warn!(
                    "stored settings invalid ({:?}); using defaults",
                    s.validate()
                );
                Self::default()
            }
            Err(e) => {
                tracing::warn!("stored settings unreadable ({e}); using defaults");
                Self::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_are_valid() {
        assert_eq!(Settings::default().validate(), Ok(()));
    }

    #[test]
    fn json_uses_the_ui_field_names() {
        let v = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(v["latencyTarget"], "1.1.1.1");
        assert_eq!(v["latency"]["amberMs"], 40.0);
        assert_eq!(v["ram"]["commitRedPct"], 90.0);
        assert_eq!(v["rateUnit"], "bits");
        assert_eq!(v["windowMode"], "pinned");
        assert_eq!(v["startOnLogin"], true);
        let back: Settings = serde_json::from_value(v).unwrap();
        assert_eq!(back, Settings::default());
        assert_eq!(
            serde_json::to_value(WindowMode::OnTop).unwrap(),
            json!("onTop")
        );
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s = Settings::from_stored(Some(json!({ "rateUnit": "bytes", "opacity": 0.5 })));
        assert_eq!(s.rate_unit, RateUnit::Bytes);
        assert_eq!(s.opacity, 0.5);
        assert_eq!(s.latency_target, "1.1.1.1");
    }

    #[test]
    fn bad_storage_falls_back_to_defaults() {
        assert_eq!(Settings::from_stored(None), Settings::default());
        assert_eq!(
            Settings::from_stored(Some(json!("nonsense"))),
            Settings::default()
        );
        assert_eq!(
            Settings::from_stored(Some(json!({ "opacity": 0.05 }))),
            Settings::default()
        );
    }

    #[test]
    fn rejects_invalid_values() {
        let bad = |f: fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            s.validate().is_err()
        };
        assert!(bad(|s| s.latency_target = "example.com".into()));
        assert!(bad(|s| s.latency_target = "256.1.1.1".into()));
        assert!(bad(|s| s.latency.red_ms = 10.0));
        assert!(bad(|s| s.latency.loss_red_pct = 120.0));
        assert!(bad(|s| s.ram.red_pct = 101.0));
        assert!(bad(|s| s.ram.amber_pct = 95.0));
        assert!(bad(|s| s.ram.commit_red_pct = 0.0));
        assert!(bad(|s| s.opacity = 0.1));
        let ok = Settings {
            latency_target: " 8.8.8.8 ".into(),
            ..Settings::default()
        };
        assert_eq!(ok.validate(), Ok(()));
        assert_eq!(ok.target(), Ipv4Addr::new(8, 8, 8, 8));
    }
}
