//! Pure GPU helpers: parsing PDH "GPU Engine" / "GPU Adapter Memory" instance
//! names, aggregating engine utilization the way Task Manager does, and picking
//! the adapter to show.
//!
//! Instance name examples:
//! * `pid_1234_luid_0x00000000_0x0000C0DE_phys_0_eng_3_engtype_3D`
//! * `luid_0x00000000_0x0000C0DE_phys_0`

use std::collections::HashMap;

/// Adapter LUID as (HighPart, LowPart), the order PDH prints them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Luid {
    pub high: i32,
    pub low: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineInstance {
    pub luid: Luid,
    pub phys: u32,
    pub eng: u32,
    pub engtype: String,
}

fn hex_u32(s: &str) -> Option<u32> {
    u32::from_str_radix(s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?, 16).ok()
}

/// Parse `luid_0xHHHHHHHH_0xLLLLLLLL` out of a token list starting at the `luid` token.
fn parse_luid(tokens: &[&str]) -> Option<Luid> {
    let i = tokens.iter().position(|t| *t == "luid")?;
    let high = hex_u32(tokens.get(i + 1)?)? as i32;
    let low = hex_u32(tokens.get(i + 2)?)?;
    Some(Luid { high, low })
}

fn token_after<'a>(tokens: &[&'a str], key: &str) -> Option<&'a str> {
    let i = tokens.iter().position(|t| *t == key)?;
    tokens.get(i + 1).copied()
}

/// Parse a `\GPU Engine(*)` instance name.
pub fn parse_engine_instance(name: &str) -> Option<EngineInstance> {
    let tokens: Vec<&str> = name.split('_').collect();
    let luid = parse_luid(&tokens)?;
    let phys = token_after(&tokens, "phys")?.parse().ok()?;
    let eng = token_after(&tokens, "eng")?.parse().ok()?;
    // The engine type is everything after "engtype_" (it may itself contain '_').
    let engtype = name.split_once("engtype_")?.1.to_string();
    if engtype.is_empty() {
        return None;
    }
    Some(EngineInstance {
        luid,
        phys,
        eng,
        engtype,
    })
}

/// Parse the LUID out of a `\GPU Adapter Memory(*)` instance name.
pub fn parse_adapter_memory_instance(name: &str) -> Option<Luid> {
    let tokens: Vec<&str> = name.split('_').collect();
    parse_luid(&tokens)
}

/// Busiest engine for one adapter.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineLoad {
    pub engtype: String,
    pub util_pct: f64,
}

/// Task-Manager-style aggregation for one adapter: sum each engine's utilization
/// across processes (capped at 100), take the busiest engine of each type, and
/// return the busiest type. Returns `None` if the adapter has no engine instances.
pub fn busiest_engine<'a, I>(samples: I, luid: Luid) -> Option<EngineLoad>
where
    I: IntoIterator<Item = (&'a str, f64)>,
{
    // (phys, eng) → (engtype, summed %)
    let mut per_engine: HashMap<(u32, u32), (String, f64)> = HashMap::new();
    for (name, value) in samples {
        let Some(inst) = parse_engine_instance(name) else {
            continue;
        };
        if inst.luid != luid || !value.is_finite() {
            continue;
        }
        let entry = per_engine
            .entry((inst.phys, inst.eng))
            .or_insert_with(|| (inst.engtype.clone(), 0.0));
        entry.1 += value.max(0.0);
    }
    let mut per_type: HashMap<String, f64> = HashMap::new();
    for (engtype, pct) in per_engine.into_values() {
        let pct = pct.min(100.0);
        let slot = per_type.entry(engtype).or_insert(0.0);
        if pct > *slot {
            *slot = pct;
        }
    }
    per_type
        .into_iter()
        // Highest load wins; ties resolve alphabetically so output is stable.
        .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(engtype, util_pct)| EngineLoad { engtype, util_pct })
}

/// Sum dedicated memory usage for one adapter across `phys_N` instances.
pub fn adapter_memory_used<'a, I>(samples: I, luid: Luid) -> u64
where
    I: IntoIterator<Item = (&'a str, f64)>,
{
    samples
        .into_iter()
        .filter(|(name, _)| parse_adapter_memory_instance(name) == Some(luid))
        .map(|(_, v)| {
            if v.is_finite() && v > 0.0 {
                v as u64
            } else {
                0
            }
        })
        .sum()
}

/// What DXGI tells us about an adapter.
#[derive(Debug, Clone, PartialEq)]
pub struct AdapterInfo {
    pub luid: Luid,
    pub name: String,
    pub vendor_id: u32,
    pub dedicated_vram: u64,
}

/// PCI vendor id of the "Microsoft Basic Render Driver" software adapter.
pub const MICROSOFT_SOFTWARE_VENDOR: u32 = 0x1414;

/// Default adapter: the one with the most dedicated VRAM, ignoring the software
/// rasterizer. `preferred` (a user setting) wins if it is present.
pub fn choose_adapter(adapters: &[AdapterInfo], preferred: Option<Luid>) -> Option<&AdapterInfo> {
    if let Some(p) = preferred {
        if let Some(a) = adapters.iter().find(|a| a.luid == p) {
            return Some(a);
        }
    }
    adapters
        .iter()
        .filter(|a| a.vendor_id != MICROSOFT_SOFTWARE_VENDOR)
        .max_by_key(|a| a.dedicated_vram)
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: Luid = Luid {
        high: 0,
        low: 0xC0DE,
    };

    #[test]
    fn parses_engine_names() {
        let i =
            parse_engine_instance("pid_1234_luid_0x00000000_0x0000C0DE_phys_0_eng_3_engtype_3D")
                .unwrap();
        assert_eq!(i.luid, L);
        assert_eq!((i.phys, i.eng), (0, 3));
        assert_eq!(i.engtype, "3D");
        let i = parse_engine_instance(
            "pid_8_luid_0x00000001_0x0000ABCD_phys_1_eng_12_engtype_Video_Decode",
        )
        .unwrap();
        assert_eq!(
            i.luid,
            Luid {
                high: 1,
                low: 0xABCD
            }
        );
        assert_eq!(i.engtype, "Video_Decode");
        assert_eq!(parse_engine_instance("_Total"), None);
        assert_eq!(
            parse_engine_instance("pid_1_luid_zz_0x1_phys_0_eng_0_engtype_3D"),
            None
        );
    }

    #[test]
    fn parses_memory_names() {
        assert_eq!(
            parse_adapter_memory_instance("luid_0x00000000_0x0000C0DE_phys_0"),
            Some(L)
        );
    }

    #[test]
    fn aggregates_like_task_manager() {
        let samples = [
            // Two processes on 3D engine 0 → 30 + 25 = 55
            (
                "pid_1_luid_0x00000000_0x0000C0DE_phys_0_eng_0_engtype_3D",
                30.0,
            ),
            (
                "pid_2_luid_0x00000000_0x0000C0DE_phys_0_eng_0_engtype_3D",
                25.0,
            ),
            // Video decode engine → 70 (busiest)
            (
                "pid_3_luid_0x00000000_0x0000C0DE_phys_0_eng_5_engtype_VideoDecode",
                70.0,
            ),
            // Copy engine → 10
            (
                "pid_1_luid_0x00000000_0x0000C0DE_phys_0_eng_2_engtype_Copy",
                10.0,
            ),
            // Another adapter must be ignored
            (
                "pid_1_luid_0x00000000_0x00001111_phys_0_eng_0_engtype_3D",
                99.0,
            ),
        ];
        let load = busiest_engine(samples.iter().map(|(n, v)| (*n, *v)), L).unwrap();
        assert_eq!(load.engtype, "VideoDecode");
        assert_eq!(load.util_pct, 70.0);
    }

    #[test]
    fn caps_engine_sum_at_100() {
        let samples = [
            (
                "pid_1_luid_0x00000000_0x0000C0DE_phys_0_eng_0_engtype_3D",
                80.0,
            ),
            (
                "pid_2_luid_0x00000000_0x0000C0DE_phys_0_eng_0_engtype_3D",
                40.0,
            ),
        ];
        let load = busiest_engine(samples.iter().map(|(n, v)| (*n, *v)), L).unwrap();
        assert_eq!(load.util_pct, 100.0);
    }

    #[test]
    fn same_type_takes_busiest_engine_not_sum() {
        let samples = [
            (
                "pid_1_luid_0x00000000_0x0000C0DE_phys_0_eng_0_engtype_3D",
                40.0,
            ),
            (
                "pid_1_luid_0x00000000_0x0000C0DE_phys_0_eng_1_engtype_3D",
                45.0,
            ),
        ];
        let load = busiest_engine(samples.iter().map(|(n, v)| (*n, *v)), L).unwrap();
        assert_eq!(load.util_pct, 45.0);
    }

    #[test]
    fn no_instances_is_none() {
        assert_eq!(busiest_engine(std::iter::empty(), L), None);
    }

    #[test]
    fn sums_vram_for_adapter() {
        let samples = [
            ("luid_0x00000000_0x0000C0DE_phys_0", 1_000.0),
            ("luid_0x00000000_0x0000C0DE_phys_1", 500.0),
            ("luid_0x00000000_0x00001111_phys_0", 7_000.0),
        ];
        assert_eq!(
            adapter_memory_used(samples.iter().map(|(n, v)| (*n, *v)), L),
            1_500
        );
    }

    #[test]
    fn picks_largest_vram_skipping_software_adapter() {
        let a = vec![
            AdapterInfo {
                luid: Luid { high: 0, low: 1 },
                name: "iGPU".into(),
                vendor_id: 0x8086,
                dedicated_vram: 128 << 20,
            },
            AdapterInfo {
                luid: Luid { high: 0, low: 2 },
                name: "dGPU".into(),
                vendor_id: 0x10DE,
                dedicated_vram: 12 << 30,
            },
            AdapterInfo {
                luid: Luid { high: 0, low: 3 },
                name: "Microsoft Basic Render Driver".into(),
                vendor_id: MICROSOFT_SOFTWARE_VENDOR,
                dedicated_vram: 64 << 30,
            },
        ];
        assert_eq!(choose_adapter(&a, None).unwrap().name, "dGPU");
        assert_eq!(
            choose_adapter(&a, Some(Luid { high: 0, low: 1 }))
                .unwrap()
                .name,
            "iGPU"
        );
        assert_eq!(
            choose_adapter(&a, Some(Luid { high: 9, low: 9 }))
                .unwrap()
                .name,
            "dGPU"
        );
        assert_eq!(choose_adapter(&[], None), None);
    }
}
