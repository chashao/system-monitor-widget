//! GPU utilization (busiest engine type, as Task Manager shows it) and
//! dedicated VRAM, from PDH "GPU Engine" / "GPU Adapter Memory" wildcard
//! counters plus DXGI adapter descriptions. Windows-only; other targets get a
//! stub that reports "Not available".

use std::time::Duration;

use crate::collector::{Collector, CollectorError, Reading};
use crate::gpu_math::Luid;

pub const INTERVAL: Duration = Duration::from_secs(1);

pub struct GpuCollector {
    #[cfg(windows)]
    inner: win::Inner,
}

impl Collector for GpuCollector {
    fn name(&self) -> &'static str {
        "gpu"
    }
    fn interval(&self) -> Duration {
        INTERVAL
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        #[cfg(windows)]
        {
            self.inner.collect()
        }
        #[cfg(not(windows))]
        {
            Err(CollectorError::Unavailable(
                "GPU metrics are Windows-only".into(),
            ))
        }
    }
}

impl GpuCollector {
    #[cfg(windows)]
    pub fn new(preferred: Option<Luid>) -> Result<Self, CollectorError> {
        Ok(Self {
            inner: win::Inner::new(preferred)?,
        })
    }

    #[cfg(not(windows))]
    pub fn new(_preferred: Option<Luid>) -> Result<Self, CollectorError> {
        Ok(Self {})
    }
}

#[cfg(windows)]
mod win {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
        PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    };

    use super::Luid;
    use crate::collector::{CollectorError, Reading};
    use crate::gpu_math::{adapter_memory_used, busiest_engine, choose_adapter, AdapterInfo};
    use crate::snapshot::GpuSnap;

    /// Owns a PDH query handle.
    struct Query(PDH_HQUERY);

    impl Drop for Query {
        fn drop(&mut self) {
            // SAFETY: the handle came from PdhOpenQueryW and is closed once.
            unsafe {
                PdhCloseQuery(self.0);
            }
        }
    }

    pub struct Inner {
        query: Query,
        engine: PDH_HCOUNTER,
        memory: PDH_HCOUNTER,
        adapter: AdapterInfo,
        primed: bool,
    }

    // SAFETY: PDH query/counter handles are not tied to the creating thread.
    // The collector is only ever used by one thread at a time (&mut self), so
    // moving it between the sampler's blocking threads is sound.
    unsafe impl Send for Inner {}

    fn dxgi_adapters() -> Result<Vec<AdapterInfo>, String> {
        // SAFETY: standard DXGI enumeration; COM objects are released on drop.
        unsafe {
            let factory: IDXGIFactory1 =
                CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
            let mut out = Vec::new();
            let mut i = 0;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(desc) = adapter.GetDesc1() else {
                    continue;
                };
                let end = desc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.Description.len());
                out.push(AdapterInfo {
                    luid: Luid {
                        high: desc.AdapterLuid.HighPart,
                        low: desc.AdapterLuid.LowPart,
                    },
                    name: String::from_utf16_lossy(&desc.Description[..end]),
                    vendor_id: desc.VendorId,
                    dedicated_vram: desc.DedicatedVideoMemory as u64,
                });
            }
            Ok(out)
        }
    }

    /// Read every instance of a wildcard counter as (instance name, value).
    fn read_array(counter: PDH_HCOUNTER) -> Result<Vec<(String, f64)>, u32> {
        // The instance list can grow between the size query and the read; retry.
        for _ in 0..3 {
            let mut size = 0u32;
            let mut count = 0u32;
            // SAFETY: size query with no buffer, as documented.
            let rc = unsafe {
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None)
            };
            if rc == 0 {
                return Ok(Vec::new()); // no instances
            }
            if rc != PDH_MORE_DATA {
                return Err(rc);
            }
            // u64 storage keeps the item array (pointers + f64) aligned.
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            // SAFETY: `buf` is at least `size` bytes and suitably aligned.
            let rc = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    Some(items),
                )
            };
            if rc == PDH_MORE_DATA {
                continue;
            }
            if rc != 0 {
                return Err(rc);
            }
            // SAFETY: PDH filled `count` items; names point into `buf`.
            let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let status = item.FmtValue.CStatus;
                if status != PDH_CSTATUS_VALID_DATA && status != PDH_CSTATUS_NEW_DATA {
                    continue;
                }
                // SAFETY: szName is a NUL-terminated string inside `buf`;
                // PDH_FMT_DOUBLE means the union holds doubleValue.
                let (name, value) = unsafe {
                    (
                        item.szName.to_string().unwrap_or_default(),
                        item.FmtValue.Anonymous.doubleValue,
                    )
                };
                out.push((name, value));
            }
            return Ok(out);
        }
        Err(PDH_MORE_DATA)
    }

    impl Inner {
        pub fn new(preferred: Option<Luid>) -> Result<Self, CollectorError> {
            let adapters = dxgi_adapters().map_err(CollectorError::Unavailable)?;
            let adapter = choose_adapter(&adapters, preferred)
                .cloned()
                .ok_or_else(|| CollectorError::Unavailable("no GPU adapter found".into()))?;

            let mut q = PDH_HQUERY::default();
            // SAFETY: out-pointers are valid; the query is owned by `Query`.
            let rc = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut q) };
            if rc != 0 {
                return Err(CollectorError::Unavailable(format!(
                    "PdhOpenQuery failed: 0x{rc:08X}"
                )));
            }
            let query = Query(q);
            let mut engine = PDH_HCOUNTER::default();
            let mut memory = PDH_HCOUNTER::default();
            // SAFETY: valid query handle and out-pointers.
            let (rc1, rc2) = unsafe {
                (
                    PdhAddEnglishCounterW(
                        query.0,
                        w!("\\GPU Engine(*)\\Utilization Percentage"),
                        0,
                        &mut engine,
                    ),
                    PdhAddEnglishCounterW(
                        query.0,
                        w!("\\GPU Adapter Memory(*)\\Dedicated Usage"),
                        0,
                        &mut memory,
                    ),
                )
            };
            if rc1 != 0 || rc2 != 0 {
                return Err(CollectorError::Unavailable(
                    "GPU performance counters missing (needs a WDDM 2.0+ driver)".into(),
                ));
            }
            // First collection establishes the baseline for rate counters.
            // SAFETY: valid query handle.
            unsafe { PdhCollectQueryData(query.0) };
            Ok(Self {
                query,
                engine,
                memory,
                adapter,
                primed: false,
            })
        }

        pub fn collect(&mut self) -> Result<Reading, CollectorError> {
            // SAFETY: valid query handle.
            let rc = unsafe { PdhCollectQueryData(self.query.0) };
            if rc != 0 {
                return Err(CollectorError::Failed(format!(
                    "PdhCollectQueryData failed: 0x{rc:08X}"
                )));
            }
            if !self.primed {
                self.primed = true;
                return Err(CollectorError::WarmingUp);
            }
            let engines = read_array(self.engine)
                .map_err(|rc| CollectorError::Failed(format!("GPU Engine read: 0x{rc:08X}")))?;
            let mem = read_array(self.memory).map_err(|rc| {
                CollectorError::Failed(format!("GPU Adapter Memory read: 0x{rc:08X}"))
            })?;
            let luid = self.adapter.luid;
            let load = busiest_engine(engines.iter().map(|(n, v)| (n.as_str(), *v)), luid);
            let (engine, util_pct) = match load {
                Some(l) => (l.engtype, l.util_pct),
                None => ("3D".to_string(), 0.0), // idle adapter: no active engine instances
            };
            Ok(Reading::Gpu(GpuSnap {
                util_pct,
                engine,
                vram_used_bytes: adapter_memory_used(
                    mem.iter().map(|(n, v)| (n.as_str(), *v)),
                    luid,
                ),
                vram_total_bytes: self.adapter.dedicated_vram,
                name: self.adapter.name.clone(),
            }))
        }
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn stub_reports_not_available() {
        let mut g = GpuCollector::new(None).unwrap();
        assert!(matches!(g.collect(), Err(CollectorError::Unavailable(_))));
    }
}
