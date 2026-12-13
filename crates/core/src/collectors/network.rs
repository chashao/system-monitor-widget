//! Network throughput on the active physical adapter.
//!
//! The platform-specific part is a [`NetSource`] (find the active adapter, read
//! its byte counters); the rate math, smoothing, adapter-change handling and
//! offline state are platform-independent and unit tested with a fake source.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use super::NetContext;
use crate::collector::{Collector, CollectorError, Reading};
use crate::rate::{CounterRate, Ema};
use crate::snapshot::NetSnap;

pub const INTERVAL: Duration = Duration::from_secs(1);
/// Fallback re-resolve interval for the active adapter / gateway. On Windows,
/// interface and route change notifications trigger a re-resolve on the next
/// tick, so this only catches anything they miss.
pub const RESOLVE_EVERY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveAdapter {
    /// Stable identifier (interface index on Windows, name elsewhere).
    pub key: String,
    /// Display name, e.g. "Wi-Fi".
    pub name: String,
    pub gateway: Option<Ipv4Addr>,
}

pub trait NetSource: Send + 'static {
    /// The adapter to follow, or `None` when offline (no usable default route).
    fn resolve(&mut self) -> Result<Option<ActiveAdapter>, String>;
    /// Cumulative (received, transmitted) byte counters for that adapter.
    fn counters(&mut self, adapter: &ActiveAdapter) -> Result<(u64, u64), String>;
    /// True if the platform signalled an interface or route change since the
    /// last call (the call clears the signal). Sources without notifications
    /// rely on [`RESOLVE_EVERY`].
    fn take_changed(&mut self) -> bool {
        false
    }
}

pub struct NetworkCollector<S: NetSource> {
    source: S,
    ctx: NetContext,
    active: Option<ActiveAdapter>,
    last_resolve: Option<Instant>,
    rx: CounterRate,
    tx: CounterRate,
    rx_ema: Ema,
    tx_ema: Ema,
}

impl<S: NetSource> NetworkCollector<S> {
    pub fn new(source: S, ctx: NetContext) -> Self {
        Self {
            source,
            ctx,
            active: None,
            last_resolve: None,
            rx: CounterRate::new(),
            tx: CounterRate::new(),
            rx_ema: Ema::with_samples(3),
            tx_ema: Ema::with_samples(3),
        }
    }

    fn reset_baseline(&mut self) {
        self.rx.reset();
        self.tx.reset();
        self.rx_ema.reset();
        self.tx_ema.reset();
    }

    /// Core logic with an explicit clock (tests drive `now`).
    pub fn collect_at(&mut self, now: Instant) -> Result<Reading, CollectorError> {
        let changed = self.source.take_changed();
        let stale = changed
            || self
                .last_resolve
                .is_none_or(|t| now.saturating_duration_since(t) >= RESOLVE_EVERY);
        if stale || self.active.is_none() {
            let resolved = self.source.resolve().map_err(CollectorError::Failed)?;
            self.last_resolve = Some(now);
            if resolved.as_ref().map(|a| &a.key) != self.active.as_ref().map(|a| &a.key) {
                // Adapter changed (Wi-Fi ↔ Ethernet, cable pulled): new baseline.
                self.reset_baseline();
            }
            self.active = resolved;
            self.ctx
                .set_gateway(self.active.as_ref().and_then(|a| a.gateway));
        }

        let Some(active) = self.active.clone() else {
            return Ok(Reading::Net(NetSnap {
                adapter: None,
                online: false,
                ..Default::default()
            }));
        };

        let (rx_bytes, tx_bytes) = match self.source.counters(&active) {
            Ok(c) => c,
            Err(e) => {
                // Adapter vanished between resolves: force a re-resolve next tick.
                self.active = None;
                self.reset_baseline();
                return Err(CollectorError::Failed(e));
            }
        };
        let rx = self.rx.update(rx_bytes, now);
        let tx = self.tx.update(tx_bytes, now);
        let (Some(rx), Some(tx)) = (rx, tx) else {
            // First sample on this adapter, or a counter reset: no spike, no value yet.
            return Err(CollectorError::WarmingUp);
        };
        Ok(Reading::Net(NetSnap {
            adapter: Some(active.name),
            rx_bps: self.rx_ema.update(rx),
            tx_bps: self.tx_ema.update(tx),
            rx_bps_raw: rx,
            tx_bps_raw: tx,
            online: true,
        }))
    }
}

impl<S: NetSource> Collector for NetworkCollector<S> {
    fn name(&self) -> &'static str {
        "net"
    }
    fn interval(&self) -> Duration {
        INTERVAL
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        self.collect_at(Instant::now())
    }
}

#[cfg(windows)]
pub use win::IpHelperSource as SystemSource;

#[cfg(not(windows))]
pub use other::SysinfoSource as SystemSource;

impl NetworkCollector<SystemSource> {
    pub fn system(ctx: NetContext) -> Result<Self, CollectorError> {
        Ok(Self::new(SystemSource::new()?, ctx))
    }
}

#[cfg(windows)]
mod win {
    //! IP Helper: default routes from GetIpForwardTable2, interface details and
    //! counters from GetIfEntry2, interface metric from GetIpInterfaceEntry.

    use std::ffi::c_void;
    use std::net::Ipv4Addr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use windows::Win32::Foundation::{HANDLE, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        CancelMibChangeNotify2, FreeMibTable, GetIfEntry2, GetIpForwardTable2, GetIpInterfaceEntry,
        NotifyIpInterfaceChange, NotifyRouteChange2, MIB_IF_ROW2, MIB_IPFORWARD_ROW2,
        MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
    };
    use windows::Win32::Networking::WinSock::AF_INET;

    use super::{ActiveAdapter, NetSource};
    use crate::adapter::{select_active, AdapterCandidate};
    use crate::collector::CollectorError;

    /// IF_OPER_STATUS::IfOperStatusUp
    const OPER_UP: i32 = 1;

    /// Follows the default route via IP Helper. Interface and IPv4 route
    /// change notifications set `changed`, so Wi-Fi ↔ Ethernet switches, cable
    /// pulls and VPNs coming up are picked up on the next tick.
    pub struct IpHelperSource {
        changed: Arc<AtomicBool>,
        handles: Vec<HANDLE>,
    }

    // SAFETY: the notification handles are only passed back to
    // CancelMibChangeNotify2 (in Drop); IP Helper allows that from any thread.
    unsafe impl Send for IpHelperSource {}

    unsafe extern "system" fn on_interface_change(
        ctx: *const c_void,
        _row: *const MIB_IPINTERFACE_ROW,
        _kind: MIB_NOTIFICATION_TYPE,
    ) {
        // SAFETY: `ctx` is the AtomicBool inside `IpHelperSource::changed`, which
        // outlives the registration (cancelled in Drop before the Arc is freed).
        unsafe { (*(ctx as *const AtomicBool)).store(true, Ordering::Release) };
    }

    unsafe extern "system" fn on_route_change(
        ctx: *const c_void,
        _row: *const MIB_IPFORWARD_ROW2,
        _kind: MIB_NOTIFICATION_TYPE,
    ) {
        // SAFETY: as in `on_interface_change`.
        unsafe { (*(ctx as *const AtomicBool)).store(true, Ordering::Release) };
    }

    impl IpHelperSource {
        pub fn new() -> Result<Self, CollectorError> {
            let changed = Arc::new(AtomicBool::new(false));
            let ctx = Arc::as_ptr(&changed) as *const c_void;
            let mut handles = Vec::new();

            let mut h = HANDLE::default();
            // SAFETY: callback and context stay valid until CancelMibChangeNotify2 in Drop.
            let rc = unsafe {
                NotifyIpInterfaceChange(
                    AF_INET,
                    Some(on_interface_change),
                    Some(ctx),
                    false,
                    &mut h,
                )
            };
            if rc == NO_ERROR {
                handles.push(h);
            } else {
                tracing::warn!(
                    "NotifyIpInterfaceChange failed ({}); polling every 30 s",
                    rc.0
                );
            }

            let mut h = HANDLE::default();
            // SAFETY: as above.
            let rc =
                unsafe { NotifyRouteChange2(AF_INET, Some(on_route_change), ctx, false, &mut h) };
            if rc == NO_ERROR {
                handles.push(h);
            } else {
                tracing::warn!("NotifyRouteChange2 failed ({}); polling every 30 s", rc.0);
            }

            Ok(Self { changed, handles })
        }
    }

    impl Drop for IpHelperSource {
        fn drop(&mut self) {
            for h in self.handles.drain(..) {
                // SAFETY: `h` came from a successful Notify* call and is cancelled once.
                // CancelMibChangeNotify2 waits for running callbacks to finish.
                let _ = unsafe { CancelMibChangeNotify2(h) };
            }
        }
    }

    fn utf16_z(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    fn if_row(index: u32) -> Result<MIB_IF_ROW2, String> {
        // SAFETY: MIB_IF_ROW2 is plain data; all-zero is a valid initial value.
        let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
        row.InterfaceIndex = index;
        // SAFETY: `row` is a valid, writable MIB_IF_ROW2 with InterfaceIndex set.
        let rc = unsafe { GetIfEntry2(&mut row) };
        if rc != NO_ERROR {
            return Err(format!("GetIfEntry2({index}) failed: {}", rc.0));
        }
        Ok(row)
    }

    fn candidates() -> Result<Vec<AdapterCandidate>, String> {
        let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
        // SAFETY: out-pointer is valid; the table is freed with FreeMibTable below.
        let rc = unsafe { GetIpForwardTable2(AF_INET, &mut table) };
        if rc != NO_ERROR || table.is_null() {
            return Err(format!("GetIpForwardTable2 failed: {}", rc.0));
        }
        let mut out = Vec::new();
        // SAFETY: the API returned a table with NumEntries rows laid out contiguously.
        let rows = unsafe {
            std::slice::from_raw_parts(
                std::ptr::addr_of!((*table).Table) as *const MIB_IPFORWARD_ROW2,
                (*table).NumEntries as usize,
            )
        };
        for r in rows {
            if r.DestinationPrefix.PrefixLength != 0 {
                continue; // only default routes (0.0.0.0/0)
            }
            // SAFETY: AF_INET table, so NextHop holds an IPv4 sockaddr.
            let gw_raw = unsafe { r.NextHop.Ipv4.sin_addr.S_un.S_addr };
            let gw = Ipv4Addr::from(gw_raw.to_ne_bytes());
            let Ok(row) = if_row(r.InterfaceIndex) else {
                continue;
            };
            // SAFETY: zeroed MIB_IPINTERFACE_ROW is valid; Family + LUID identify it.
            let mut ip: MIB_IPINTERFACE_ROW = unsafe { std::mem::zeroed() };
            ip.Family = AF_INET;
            ip.InterfaceLuid = r.InterfaceLuid;
            let if_metric = if unsafe { GetIpInterfaceEntry(&mut ip) } == NO_ERROR {
                ip.Metric
            } else {
                0
            };
            out.push(AdapterCandidate {
                index: r.InterfaceIndex,
                alias: utf16_z(&row.Alias),
                description: utf16_z(&row.Description),
                if_type: row.Type,
                // Bit 0 of InterfaceAndOperStatusFlags is HardwareInterface.
                hardware: row.InterfaceAndOperStatusFlags._bitfield & 1 != 0,
                oper_up: row.OperStatus.0 == OPER_UP,
                gateway: (!gw.is_unspecified()).then_some(gw),
                metric: r.Metric.saturating_add(if_metric),
            });
        }
        // SAFETY: `table` came from GetIpForwardTable2.
        unsafe { FreeMibTable(table as *const _) };
        Ok(out)
    }

    impl NetSource for IpHelperSource {
        fn resolve(&mut self) -> Result<Option<ActiveAdapter>, String> {
            let c = candidates()?;
            Ok(select_active(&c).map(|a| ActiveAdapter {
                key: a.index.to_string(),
                name: a.alias.clone(),
                gateway: a.gateway,
            }))
        }

        fn counters(&mut self, adapter: &ActiveAdapter) -> Result<(u64, u64), String> {
            let index: u32 = adapter.key.parse().map_err(|_| "bad interface key")?;
            let row = if_row(index)?;
            if row.OperStatus.0 != OPER_UP {
                return Err(format!("{} is down", adapter.name));
            }
            Ok((row.InOctets, row.OutOctets))
        }

        fn take_changed(&mut self) -> bool {
            self.changed.swap(false, Ordering::AcqRel)
        }
    }
}

#[cfg(not(windows))]
mod other {
    //! Non-Windows fallback (development only): sysinfo counters, default
    //! route from /proc/net/route where available.

    use sysinfo::Networks;

    use super::{ActiveAdapter, NetSource};
    use crate::adapter::{is_virtual_name, parse_proc_net_route};
    use crate::collector::CollectorError;
    use crate::collectors::sysinfo_err;

    pub struct SysinfoSource {
        networks: Networks,
    }

    impl SysinfoSource {
        pub fn new() -> Result<Self, CollectorError> {
            Ok(Self {
                networks: Networks::new_with_refreshed_list().map_err(sysinfo_err)?,
            })
        }
    }

    impl NetSource for SysinfoSource {
        fn resolve(&mut self) -> Result<Option<ActiveAdapter>, String> {
            self.networks.refresh(true);
            if let Some((iface, gw)) = std::fs::read_to_string("/proc/net/route")
                .ok()
                .and_then(|t| parse_proc_net_route(&t))
            {
                if !is_virtual_name(&iface) {
                    return Ok(Some(ActiveAdapter {
                        key: iface.clone(),
                        name: iface,
                        gateway: Some(gw),
                    }));
                }
            }
            // No route table: busiest non-virtual interface, no gateway.
            Ok(self
                .networks
                .iter()
                .filter(|(n, _)| !is_virtual_name(&n.to_string_lossy()))
                .max_by_key(|(_, d)| d.total_received() + d.total_transmitted())
                .map(|(n, _)| {
                    let name = n.to_string_lossy().into_owned();
                    ActiveAdapter {
                        key: name.clone(),
                        name,
                        gateway: None,
                    }
                }))
        }

        fn counters(&mut self, adapter: &ActiveAdapter) -> Result<(u64, u64), String> {
            self.networks.refresh(false);
            self.networks
                .iter()
                .find(|(n, _)| n.to_string_lossy() == adapter.key)
                .map(|(_, d)| (d.total_received(), d.total_transmitted()))
                .ok_or_else(|| format!("{} disappeared", adapter.name))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Fake source: scripted adapter and counter values.
    struct Fake {
        adapter: Option<ActiveAdapter>,
        counters: VecDeque<Result<(u64, u64), String>>,
        resolves: usize,
        changed: bool,
    }

    impl NetSource for Fake {
        fn resolve(&mut self) -> Result<Option<ActiveAdapter>, String> {
            self.resolves += 1;
            Ok(self.adapter.clone())
        }
        fn counters(&mut self, _: &ActiveAdapter) -> Result<(u64, u64), String> {
            self.counters.pop_front().unwrap_or(Err("exhausted".into()))
        }
        fn take_changed(&mut self) -> bool {
            std::mem::take(&mut self.changed)
        }
    }

    fn wifi() -> ActiveAdapter {
        ActiveAdapter {
            key: "7".into(),
            name: "Wi-Fi".into(),
            gateway: Some(Ipv4Addr::new(192, 168, 1, 1)),
        }
    }

    fn net(r: Result<Reading, CollectorError>) -> NetSnap {
        match r {
            Ok(Reading::Net(n)) => n,
            other => panic!("expected net reading, got {other:?}"),
        }
    }

    #[test]
    fn computes_rates_and_publishes_gateway() {
        let ctx = NetContext::default();
        let src = Fake {
            adapter: Some(wifi()),
            counters: vec![Ok((0, 0)), Ok((1_000, 100)), Ok((3_000, 300))].into(),
            resolves: 0,
            changed: false,
        };
        let mut c = NetworkCollector::new(src, ctx.clone());
        let t0 = Instant::now();
        assert_eq!(c.collect_at(t0), Err(CollectorError::WarmingUp));
        assert_eq!(ctx.gateway(), Some(Ipv4Addr::new(192, 168, 1, 1)));
        let n = net(c.collect_at(t0 + Duration::from_secs(1)));
        assert_eq!((n.rx_bps_raw, n.tx_bps_raw), (1_000.0, 100.0));
        assert_eq!(n.adapter.as_deref(), Some("Wi-Fi"));
        let n = net(c.collect_at(t0 + Duration::from_secs(2)));
        assert_eq!(n.rx_bps_raw, 2_000.0);
        assert_eq!(n.rx_bps, 1_500.0); // EMA(1000, 2000) with alpha 0.5
        assert!(n.online);
    }

    #[test]
    fn counter_reset_drops_sample() {
        let src = Fake {
            adapter: Some(wifi()),
            counters: vec![Ok((5_000, 0)), Ok((10, 0)), Ok((1_010, 0))].into(),
            resolves: 0,
            changed: false,
        };
        let mut c = NetworkCollector::new(src, NetContext::default());
        let t0 = Instant::now();
        let _ = c.collect_at(t0);
        assert_eq!(
            c.collect_at(t0 + Duration::from_secs(1)),
            Err(CollectorError::WarmingUp)
        );
        let n = net(c.collect_at(t0 + Duration::from_secs(2)));
        assert_eq!(n.rx_bps_raw, 1_000.0);
    }

    #[test]
    fn offline_reports_not_online_and_clears_gateway() {
        let ctx = NetContext::default();
        ctx.set_gateway(Some(Ipv4Addr::new(10, 0, 0, 1)));
        let src = Fake {
            adapter: None,
            counters: VecDeque::new(),
            resolves: 0,
            changed: false,
        };
        let mut c = NetworkCollector::new(src, ctx.clone());
        let n = net(c.collect_at(Instant::now()));
        assert!(!n.online);
        assert_eq!(n.adapter, None);
        assert_eq!(ctx.gateway(), None);
    }

    #[test]
    fn re_resolves_periodically_not_every_tick() {
        let src = Fake {
            adapter: Some(wifi()),
            counters: (0..40).map(|i| Ok((i * 10, i))).collect(),
            resolves: 0,
            changed: false,
        };
        let mut c = NetworkCollector::new(src, NetContext::default());
        let t0 = Instant::now();
        let every = RESOLVE_EVERY.as_secs();
        for i in 0..=every {
            let _ = c.collect_at(t0 + Duration::from_secs(i));
        }
        assert_eq!(c.source.resolves, 2); // t=0 and t=RESOLVE_EVERY
    }

    #[test]
    fn change_notification_re_resolves_on_the_next_tick() {
        let ctx = NetContext::default();
        let src = Fake {
            adapter: Some(wifi()),
            counters: (0..10).map(|i| Ok((i * 1_000, 0))).collect(),
            resolves: 0,
            changed: false,
        };
        let mut c = NetworkCollector::new(src, ctx.clone());
        let t0 = Instant::now();
        let _ = c.collect_at(t0);
        assert!(net(c.collect_at(t0 + Duration::from_secs(1))).online);
        assert_eq!(c.source.resolves, 1);

        // Ethernet plugged in: the platform signals a change; the next tick
        // re-resolves at once, publishes the new gateway and starts a new baseline.
        c.source.adapter = Some(ActiveAdapter {
            key: "12".into(),
            name: "Ethernet".into(),
            gateway: Some(Ipv4Addr::new(10, 0, 0, 1)),
        });
        c.source.changed = true;
        assert_eq!(
            c.collect_at(t0 + Duration::from_secs(2)),
            Err(CollectorError::WarmingUp)
        );
        assert_eq!(c.source.resolves, 2);
        assert_eq!(ctx.gateway(), Some(Ipv4Addr::new(10, 0, 0, 1)));
        let n = net(c.collect_at(t0 + Duration::from_secs(3)));
        assert_eq!(n.adapter.as_deref(), Some("Ethernet"));
        assert_eq!(c.source.resolves, 2); // the signal was consumed
    }

    #[test]
    fn counter_error_forces_re_resolve() {
        let src = Fake {
            adapter: Some(wifi()),
            counters: vec![Ok((0, 0)), Err("gone".into()), Ok((0, 0))].into(),
            resolves: 0,
            changed: false,
        };
        let mut c = NetworkCollector::new(src, NetContext::default());
        let t0 = Instant::now();
        let _ = c.collect_at(t0);
        assert!(matches!(
            c.collect_at(t0 + Duration::from_secs(1)),
            Err(CollectorError::Failed(_))
        ));
        let _ = c.collect_at(t0 + Duration::from_secs(2));
        assert_eq!(c.source.resolves, 2);
    }
}
