//! The batched `metrics://snapshot` payload sent to the UI once per tick.
//!
//! Field names follow the design doc's schema (camelCase JSON). A metric that
//! is `null` with no entry in `errors` is still warming up; a metric with an
//! entry in `errors` is degraded.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::rtt::ProbeMethod;
use crate::units::{format_bytes, format_rate, pct, RateUnit};

/// Tauri event name for snapshots.
pub const SNAPSHOT_EVENT: &str = "metrics://snapshot";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Unix epoch milliseconds.
    pub ts: u64,
    pub cpu: Option<CpuSnap>,
    pub gpu: Option<GpuSnap>,
    pub ram: Option<RamSnap>,
    pub net: Option<NetSnap>,
    pub latency: Option<LatencySnap>,
    pub disks: Option<Vec<DiskSnap>>,
    /// Collector name (`cpu`, `gpu`, `ram`, `net`, `latency`, `disks`) → message.
    pub errors: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuSnap {
    /// 0–100, all logical cores.
    pub total: f32,
    pub cores: Vec<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSnap {
    /// Utilization of the busiest engine type, 0–100.
    pub util_pct: f64,
    /// Engine type label, e.g. "3D", "VideoDecode".
    pub engine: String,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    /// Adapter description from DXGI.
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RamSnap {
    /// Total − available ("In use" in Task Manager).
    pub used_bytes: u64,
    pub total_bytes: u64,
    /// Commit charge; `None` where the platform does not expose it.
    pub commit_used: Option<u64>,
    pub commit_limit: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetSnap {
    /// Name of the active physical adapter; `None` when offline.
    pub adapter: Option<String>,
    /// Bytes per second, 3-sample EMA (headline number).
    pub rx_bps: f64,
    pub tx_bps: f64,
    /// Bytes per second, unsmoothed (sparkline).
    pub rx_bps_raw: f64,
    pub tx_bps_raw: f64,
    pub online: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeStatsSnap {
    pub target: String,
    pub method: Option<ProbeMethod>,
    /// `None` when every probe in the window was lost.
    pub median_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub loss_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatencySnap {
    /// `tcp` if any target fell back to TCP 443, else `icmp`.
    pub method: ProbeMethod,
    /// `None` when there is no default gateway (offline).
    pub gateway: Option<ProbeStatsSnap>,
    pub internet: Option<ProbeStatsSnap>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSnap {
    pub mount: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
}

/// One-line-per-metric tray tooltip (kept under Windows' 127-character limit).
pub fn tooltip_text(s: &Snapshot, unit: RateUnit) -> String {
    let mut parts = Vec::with_capacity(5);
    parts.push(match &s.cpu {
        Some(c) => format!("CPU {:.0}%", c.total),
        None => "CPU —".to_string(),
    });
    parts.push(match &s.gpu {
        Some(g) => format!("GPU {:.0}%", g.util_pct),
        None => "GPU —".to_string(),
    });
    parts.push(match &s.ram {
        Some(r) => format!("RAM {:.0}%", pct(r.used_bytes, r.total_bytes)),
        None => "RAM —".to_string(),
    });
    parts.push(match &s.net {
        Some(n) if n.online => format!(
            "↓{} ↑{}",
            format_rate(n.rx_bps, unit),
            format_rate(n.tx_bps, unit)
        ),
        Some(_) => "Offline".to_string(),
        None => "Net —".to_string(),
    });
    parts.push(
        match s
            .latency
            .as_ref()
            .and_then(|l| l.internet.as_ref())
            .and_then(|i| i.median_ms)
        {
            Some(ms) => format!("Ping {ms:.0} ms"),
            None => "Ping —".to_string(),
        },
    );
    let mut text = parts.join("\n");
    if text.chars().count() > 127 {
        text = text.chars().take(127).collect();
    }
    text
}

/// Compact single-line rendering for the sampler CLI.
pub fn summary_line(s: &Snapshot, unit: RateUnit) -> String {
    let mut out = Vec::new();
    out.push(match &s.cpu {
        Some(c) => format!("CPU {:5.1}% ({} cores)", c.total, c.cores.len()),
        None => "CPU   …".into(),
    });
    out.push(match &s.gpu {
        Some(g) => format!(
            "GPU {:5.1}% {} VRAM {}/{}",
            g.util_pct,
            g.engine,
            format_bytes(g.vram_used_bytes),
            format_bytes(g.vram_total_bytes)
        ),
        None => "GPU   …".into(),
    });
    out.push(match &s.ram {
        Some(r) => {
            let mut t = format!(
                "RAM {}/{} ({:.0}%)",
                format_bytes(r.used_bytes),
                format_bytes(r.total_bytes),
                pct(r.used_bytes, r.total_bytes)
            );
            if let (Some(u), Some(l)) = (r.commit_used, r.commit_limit) {
                t.push_str(&format!(" commit {}/{}", format_bytes(u), format_bytes(l)));
            }
            t
        }
        None => "RAM …".into(),
    });
    out.push(match &s.net {
        Some(n) if n.online => format!(
            "NET [{}] ↓{} ↑{}",
            n.adapter.as_deref().unwrap_or("?"),
            format_rate(n.rx_bps, unit),
            format_rate(n.tx_bps, unit)
        ),
        Some(_) => "NET offline".into(),
        None => "NET …".into(),
    });
    out.push(match &s.latency {
        Some(l) => {
            let fmt = |p: &Option<ProbeStatsSnap>, label: &str| match p {
                Some(p) => format!(
                    "{label} {} ±{} loss {:.0}%",
                    p.median_ms
                        .map(|m| format!("{m:.0} ms"))
                        .unwrap_or_else(|| "— ms".into()),
                    p.jitter_ms
                        .map(|j| format!("{j:.0}"))
                        .unwrap_or_else(|| "—".into()),
                    p.loss_pct
                ),
                None => format!("{label} n/a"),
            };
            format!(
                "LAT[{}] {} | {}",
                match l.method {
                    ProbeMethod::Icmp => "ICMP",
                    ProbeMethod::Tcp => "TCP",
                },
                fmt(&l.gateway, "gw"),
                fmt(&l.internet, "inet")
            )
        }
        None => "LAT …".into(),
    });
    out.push(match &s.disks {
        Some(d) => d
            .iter()
            .map(|d| {
                format!(
                    "{} {:.0}% ({} free)",
                    d.mount,
                    pct(d.used_bytes, d.total_bytes),
                    format_bytes(d.total_bytes.saturating_sub(d.used_bytes))
                )
            })
            .collect::<Vec<_>>()
            .join(", "),
        None => "DISK …".into(),
    });
    let mut line = out.join(" | ");
    for (k, v) in &s.errors {
        line.push_str(&format!(" | !{k}: {v}"));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Snapshot {
        Snapshot {
            ts: 1765657200123,
            cpu: Some(CpuSnap {
                total: 23.4,
                cores: vec![18.0, 31.2],
            }),
            gpu: Some(GpuSnap {
                util_pct: 12.5,
                engine: "3D".into(),
                vram_used_bytes: 2147483648,
                vram_total_bytes: 12884901888,
                name: "Test GPU".into(),
            }),
            ram: Some(RamSnap {
                used_bytes: 13958643712,
                total_bytes: 34359738368,
                commit_used: Some(19327352832),
                commit_limit: Some(39728447488),
            }),
            net: Some(NetSnap {
                adapter: Some("Wi-Fi".into()),
                rx_bps: 6_025_000.0,
                tx_bps: 387_500.0,
                rx_bps_raw: 6_000_000.0,
                tx_bps_raw: 400_000.0,
                online: true,
            }),
            latency: Some(LatencySnap {
                method: ProbeMethod::Icmp,
                gateway: Some(ProbeStatsSnap {
                    target: "192.168.1.1".into(),
                    method: Some(ProbeMethod::Icmp),
                    median_ms: Some(3.0),
                    jitter_ms: Some(1.0),
                    loss_pct: 0.0,
                }),
                internet: Some(ProbeStatsSnap {
                    target: "1.1.1.1".into(),
                    method: Some(ProbeMethod::Icmp),
                    median_ms: Some(14.0),
                    jitter_ms: Some(2.0),
                    loss_pct: 0.0,
                }),
            }),
            disks: Some(vec![DiskSnap {
                mount: "C:\\".into(),
                used_bytes: 612000000000,
                total_bytes: 1000000000000,
            }]),
            errors: BTreeMap::new(),
        }
    }

    #[test]
    fn serializes_to_doc_schema_names() {
        let v = serde_json::to_value(sample()).unwrap();
        assert_eq!(v["cpu"]["total"], 23.4f32 as f64);
        assert_eq!(v["gpu"]["utilPct"], 12.5);
        assert_eq!(v["gpu"]["vramTotalBytes"], 12884901888u64);
        assert_eq!(v["ram"]["commitLimit"], 39728447488u64);
        assert_eq!(v["net"]["rxBps"], 6_025_000.0);
        assert_eq!(v["net"]["online"], true);
        assert_eq!(v["latency"]["method"], "icmp");
        assert_eq!(v["latency"]["internet"]["medianMs"], 14.0);
        assert_eq!(v["disks"][0]["mount"], "C:\\");
        assert!(v["errors"].as_object().unwrap().is_empty());
    }

    #[test]
    fn round_trips() {
        let s = sample();
        let json = serde_json::to_string(&s).unwrap();
        let back: Snapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
        // About 1 KB per tick, as budgeted in the doc.
        assert!(json.len() < 1500, "snapshot is {} bytes", json.len());
    }

    #[test]
    fn tooltip_contents() {
        let t = tooltip_text(&sample(), RateUnit::Bits);
        assert!(t.contains("CPU 23%"));
        assert!(t.contains("GPU 12%") || t.contains("GPU 13%"));
        assert!(t.contains("RAM 41%"));
        assert!(t.contains("↓48.2 Mb/s"));
        assert!(t.contains("Ping 14 ms"));
        assert!(t.chars().count() <= 127);
    }

    #[test]
    fn tooltip_warming_up_and_offline() {
        let mut s = Snapshot::default();
        assert!(tooltip_text(&s, RateUnit::Bits).contains("CPU —"));
        s.net = Some(NetSnap::default());
        assert!(tooltip_text(&s, RateUnit::Bits).contains("Offline"));
    }

    #[test]
    fn summary_line_includes_errors() {
        let mut s = sample();
        s.errors.insert("gpu".into(), "Not available".into());
        let line = summary_line(&s, RateUnit::Bits);
        assert!(line.contains("!gpu: Not available"));
        assert!(line.contains("C:\\ 61%"));
    }
}
