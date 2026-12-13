//! Human-readable formatting used by the CLI and the tray tooltip.
//! (The web UI has a TypeScript twin in `ui/src/format.ts`.)

use serde::{Deserialize, Serialize};

/// How network rates are displayed. Bits by default, because that is how
/// connection speeds are sold.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RateUnit {
    #[default]
    Bits,
    Bytes,
}

/// Three significant-ish digits: 2 decimals below 10, 1 below 100, none above.
fn fmt_num(v: f64) -> String {
    let a = v.abs();
    if a < 10.0 {
        format!("{v:.2}")
    } else if a < 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.0}")
    }
}

/// Auto-scaled rate (decimal prefixes) from a bytes-per-second value.
/// `format_rate(48_200_000.0 / 8.0, Bits)` → `"48.2 Mb/s"`.
pub fn format_rate(bytes_per_sec: f64, unit: RateUnit) -> String {
    let (value, suffixes): (f64, [&str; 4]) = match unit {
        RateUnit::Bits => (bytes_per_sec * 8.0, ["b/s", "Kb/s", "Mb/s", "Gb/s"]),
        RateUnit::Bytes => (bytes_per_sec, ["B/s", "KB/s", "MB/s", "GB/s"]),
    };
    let value = value.max(0.0);
    let mut scaled = value;
    let mut idx = 0;
    while scaled >= 1000.0 && idx < suffixes.len() - 1 {
        scaled /= 1000.0;
        idx += 1;
    }
    // Rounding can push 999.6 up to "1000"; rescale so we print "1.00 Mb/s".
    if fmt_num(scaled) == "1000" && idx < suffixes.len() - 1 {
        scaled /= 1000.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{scaled:.0} {}", suffixes[0])
    } else {
        format!("{} {}", fmt_num(scaled), suffixes[idx])
    }
}

/// Binary sizes (1024-based) labelled "GB"/"TB" to match File Explorer and Task Manager.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut idx = 0;
    while v >= 1024.0 && idx < UNITS.len() - 1 {
        v /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{} {}", fmt_num(v), UNITS[idx])
    }
}

/// Percentage with one decimal, e.g. `"23.4%"`.
pub fn format_pct(pct: f64) -> String {
    format!("{pct:.1}%")
}

/// Share of `part` in `total` as 0–100 (0 when total is 0).
pub fn pct(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 * 100.0 / total as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_in_bits() {
        assert_eq!(format_rate(0.0, RateUnit::Bits), "0 b/s");
        assert_eq!(format_rate(100.0, RateUnit::Bits), "800 b/s");
        assert_eq!(format_rate(6_025_000.0, RateUnit::Bits), "48.2 Mb/s");
        assert_eq!(format_rate(125_000_000.0, RateUnit::Bits), "1.00 Gb/s");
        assert_eq!(format_rate(1_250_000.0, RateUnit::Bits), "10.0 Mb/s");
    }

    #[test]
    fn rate_in_bytes() {
        assert_eq!(format_rate(512.0, RateUnit::Bytes), "512 B/s");
        assert_eq!(format_rate(1_500.0, RateUnit::Bytes), "1.50 KB/s");
        assert_eq!(format_rate(250_000_000.0, RateUnit::Bytes), "250 MB/s");
    }

    #[test]
    fn rate_rounding_rolls_over_prefix() {
        assert_eq!(format_rate(999_600.0, RateUnit::Bytes), "1.00 MB/s");
    }

    #[test]
    fn rate_clamps_negative() {
        assert_eq!(format_rate(-5.0, RateUnit::Bytes), "0 B/s");
    }

    #[test]
    fn bytes_are_binary() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
        assert_eq!(format_bytes(13_958_643_712), "13.0 GB");
        assert_eq!(format_bytes(1_000_000_000_000), "931 GB");
        assert_eq!(format_bytes(2 * 1024u64.pow(4)), "2.00 TB");
    }

    #[test]
    fn percentages() {
        assert_eq!(pct(1, 4), 25.0);
        assert_eq!(pct(1, 0), 0.0);
        assert_eq!(format_pct(23.44), "23.4%");
    }
}
