//! Latency to the default gateway and a public host, one probe per target per
//! run (every 2 s). ICMP via IcmpSendEcho2 on Windows (no admin rights needed),
//! falling back to a TCP connect on port 443 when ICMP looks blocked.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use super::NetContext;
use crate::collector::{Collector, CollectorError, Reading};
use crate::rtt::{MethodSelector, ProbeMethod, RttWindow};
use crate::snapshot::{LatencySnap, ProbeStatsSnap};

pub const INTERVAL: Duration = Duration::from_secs(2);
pub const TCP_PORT: u16 = 443;

/// Sends single probes. `icmp` returns `Err` when ICMP itself is unusable
/// (API failure, unsupported OS) rather than a lost packet.
pub trait Prober: Send + Sync + 'static {
    fn icmp(&self, addr: Ipv4Addr, timeout: Duration) -> Result<Option<f64>, String>;
    fn tcp(&self, addr: Ipv4Addr, timeout: Duration) -> Option<f64>;
}

/// Probe state for one target.
#[derive(Debug, Clone)]
pub struct Target {
    pub addr: Ipv4Addr,
    window: RttWindow,
    selector: MethodSelector,
}

impl Target {
    pub fn new(addr: Ipv4Addr) -> Self {
        Self {
            addr,
            window: RttWindow::default(),
            selector: MethodSelector::default(),
        }
    }

    pub fn method(&self) -> ProbeMethod {
        self.selector.current()
    }

    /// One probe following the Auto policy; records the result in the window.
    pub fn probe<P: Prober + ?Sized>(&mut self, p: &P, timeout: Duration) -> Option<f64> {
        let rtt = match self.selector.current() {
            ProbeMethod::Icmp => match p.icmp(self.addr, timeout) {
                Ok(Some(ms)) => {
                    self.selector.record_icmp(true);
                    Some(ms)
                }
                Ok(None) => {
                    if self.selector.record_icmp(false) {
                        let t = p.tcp(self.addr, timeout);
                        self.selector.record_tcp(t.is_some());
                        t
                    } else {
                        None
                    }
                }
                Err(_) => {
                    // ICMP unusable here: try TCP straight away.
                    let t = p.tcp(self.addr, timeout);
                    self.selector.record_tcp(t.is_some());
                    t
                }
            },
            ProbeMethod::Tcp => {
                let t = p.tcp(self.addr, timeout);
                self.selector.record_tcp(t.is_some());
                t
            }
        };
        self.window.push(rtt);
        rtt
    }

    pub fn stats(&self) -> Option<ProbeStatsSnap> {
        let s = self.window.stats()?;
        Some(ProbeStatsSnap {
            target: self.addr.to_string(),
            method: Some(self.selector.current()),
            median_ms: s.median_ms,
            jitter_ms: s.jitter_ms,
            loss_pct: s.loss_pct,
        })
    }
}

pub struct LatencyCollector<P: Prober> {
    prober: P,
    ctx: NetContext,
    timeout: Duration,
    internet: Target,
    gateway: Option<Target>,
}

impl<P: Prober> LatencyCollector<P> {
    pub fn new(prober: P, ctx: NetContext, internet: Ipv4Addr, timeout: Duration) -> Self {
        Self {
            prober,
            ctx,
            timeout,
            internet: Target::new(internet),
            gateway: None,
        }
    }

    fn sync_gateway(&mut self) {
        let gw = self.ctx.gateway();
        if gw != self.gateway.as_ref().map(|t| t.addr) {
            // New gateway (or none, when offline): start a fresh window.
            self.gateway = gw.map(Target::new);
        }
    }

    pub fn snapshot(&self) -> LatencySnap {
        let gateway = self.gateway.as_ref().and_then(Target::stats);
        let internet = self.internet.stats();
        let any_tcp = self.internet.method() == ProbeMethod::Tcp
            || self
                .gateway
                .as_ref()
                .is_some_and(|g| g.method() == ProbeMethod::Tcp);
        LatencySnap {
            method: if any_tcp {
                ProbeMethod::Tcp
            } else {
                ProbeMethod::Icmp
            },
            gateway,
            internet,
        }
    }
}

impl<P: Prober> Collector for LatencyCollector<P> {
    fn name(&self) -> &'static str {
        "latency"
    }
    fn interval(&self) -> Duration {
        INTERVAL
    }
    fn collect(&mut self) -> Result<Reading, CollectorError> {
        self.sync_gateway();
        let timeout = self.timeout;
        let prober = &self.prober;
        let internet = &mut self.internet;
        let gateway = &mut self.gateway;
        // Probe both targets in parallel so a timeout on one doesn't delay the other.
        std::thread::scope(|s| {
            if let Some(gw) = gateway.as_mut() {
                s.spawn(move || {
                    gw.probe(prober, timeout);
                });
            }
            internet.probe(prober, timeout);
        });
        Ok(Reading::Latency(self.snapshot()))
    }
}

/// Time a TCP connect. A refused connection (RST) still proves the host is
/// reachable and its round-trip time is just as valid.
///
/// Windows retries a refused SYN (about 2 s on loopback), so there a refused
/// connect usually hits `timeout` first and yields `None`. The real probe
/// targets port 443 on a public resolver, which accepts, so only the
/// accepted-connection path matters in practice.
pub fn tcp_connect_rtt(addr: Ipv4Addr, port: u16, timeout: Duration) -> Option<f64> {
    let start = Instant::now();
    match TcpStream::connect_timeout(&SocketAddr::new(IpAddr::V4(addr), port), timeout) {
        Ok(_) => Some(start.elapsed().as_secs_f64() * 1000.0),
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            Some(start.elapsed().as_secs_f64() * 1000.0)
        }
        Err(_) => None,
    }
}

/// The real prober for this platform.
pub struct SystemProber;

impl Prober for SystemProber {
    fn icmp(&self, addr: Ipv4Addr, timeout: Duration) -> Result<Option<f64>, String> {
        icmp_echo(addr, timeout)
    }
    fn tcp(&self, addr: Ipv4Addr, timeout: Duration) -> Option<f64> {
        tcp_connect_rtt(addr, TCP_PORT, timeout)
    }
}

impl LatencyCollector<SystemProber> {
    pub fn system(ctx: NetContext, internet: Ipv4Addr, timeout: Duration) -> Self {
        Self::new(SystemProber, ctx, internet, timeout)
    }
}

#[cfg(windows)]
fn icmp_echo(addr: Ipv4Addr, timeout: Duration) -> Result<Option<f64>, String> {
    use windows::Win32::NetworkManagement::IpHelper::{
        IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho2, ICMP_ECHO_REPLY, IP_SUCCESS,
    };

    const PAYLOAD: [u8; 32] = *b"sysmon-widget-latency-probe-0000";
    // Reply buffer must hold one ICMP_ECHO_REPLY + payload + 8 bytes (ICMP error
    // data) + IO_STATUS_BLOCK; 256 bytes is ample. u64 storage keeps it aligned.
    let mut reply = [0u64; 32];

    // SAFETY: plain Win32 calls with valid buffers; the handle is closed below.
    unsafe {
        let handle = IcmpCreateFile().map_err(|e| format!("IcmpCreateFile: {e}"))?;
        let n = IcmpSendEcho2(
            handle,
            None,
            None,
            None,
            u32::from_ne_bytes(addr.octets()),
            PAYLOAD.as_ptr().cast(),
            PAYLOAD.len() as u16,
            None,
            reply.as_mut_ptr().cast(),
            std::mem::size_of_val(&reply) as u32,
            timeout.as_millis().clamp(1, u32::MAX as u128) as u32,
        );
        let _ = IcmpCloseHandle(handle);
        if n == 0 {
            // Timed out or unreachable: a lost probe, not an API failure.
            return Ok(None);
        }
        let r = &*(reply.as_ptr() as *const ICMP_ECHO_REPLY);
        Ok((r.Status == IP_SUCCESS).then_some(r.RoundTripTime as f64))
    }
}

#[cfg(not(windows))]
fn icmp_echo(_addr: Ipv4Addr, _timeout: Duration) -> Result<Option<f64>, String> {
    // Unprivileged ICMP needs platform-specific sockets; non-Windows builds are
    // for development only, so they always use the TCP fallback.
    Err("ICMP probes are Windows-only".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// ICMP and TCP outcomes per address, consumed in order (last repeats).
    #[derive(Default)]
    struct FakeProber {
        icmp: Mutex<Vec<Result<Option<f64>, String>>>,
        tcp: Mutex<Vec<Option<f64>>>,
    }

    fn take<T: Clone>(v: &Mutex<Vec<T>>) -> T {
        let mut v = v.lock().unwrap();
        if v.len() > 1 {
            v.remove(0)
        } else {
            v[0].clone()
        }
    }

    impl Prober for FakeProber {
        fn icmp(&self, _: Ipv4Addr, _: Duration) -> Result<Option<f64>, String> {
            take(&self.icmp)
        }
        fn tcp(&self, _: Ipv4Addr, _: Duration) -> Option<f64> {
            take(&self.tcp)
        }
    }

    const T: Duration = Duration::from_millis(10);

    #[test]
    fn icmp_success_path() {
        let p = FakeProber {
            icmp: Mutex::new(vec![Ok(Some(12.0))]),
            tcp: Mutex::new(vec![None]),
        };
        let mut t = Target::new(Ipv4Addr::new(1, 1, 1, 1));
        for _ in 0..3 {
            assert_eq!(t.probe(&p, T), Some(12.0));
        }
        let s = t.stats().unwrap();
        assert_eq!(s.median_ms, Some(12.0));
        assert_eq!(s.method, Some(ProbeMethod::Icmp));
    }

    #[test]
    fn blocked_icmp_falls_back_to_tcp() {
        let p = FakeProber {
            icmp: Mutex::new(vec![Ok(None)]),
            tcp: Mutex::new(vec![Some(20.0)]),
        };
        let mut t = Target::new(Ipv4Addr::new(1, 1, 1, 1));
        assert_eq!(t.probe(&p, T), None);
        assert_eq!(t.probe(&p, T), None);
        assert_eq!(t.probe(&p, T), Some(20.0)); // 3rd loss → TCP tried and works
        assert_eq!(t.method(), ProbeMethod::Tcp);
        assert_eq!(t.probe(&p, T), Some(20.0));
        let s = t.stats().unwrap();
        assert_eq!(s.loss_pct, 50.0);
    }

    #[test]
    fn icmp_unsupported_uses_tcp_immediately() {
        let p = FakeProber {
            icmp: Mutex::new(vec![Err("unsupported".into())]),
            tcp: Mutex::new(vec![Some(5.0)]),
        };
        let mut t = Target::new(Ipv4Addr::new(1, 1, 1, 1));
        assert_eq!(t.probe(&p, T), Some(5.0));
        assert_eq!(t.method(), ProbeMethod::Tcp);
    }

    #[test]
    fn collector_follows_gateway_changes() {
        let ctx = NetContext::default();
        let p = FakeProber {
            icmp: Mutex::new(vec![Ok(Some(3.0))]),
            tcp: Mutex::new(vec![None]),
        };
        let mut c = LatencyCollector::new(p, ctx.clone(), Ipv4Addr::new(1, 1, 1, 1), T);
        let Ok(Reading::Latency(l)) = c.collect() else {
            panic!()
        };
        assert!(l.gateway.is_none());
        assert_eq!(l.internet.unwrap().median_ms, Some(3.0));

        ctx.set_gateway(Some(Ipv4Addr::new(192, 168, 1, 1)));
        let Ok(Reading::Latency(l)) = c.collect() else {
            panic!()
        };
        let gw = l.gateway.unwrap();
        assert_eq!(gw.target, "192.168.1.1");
        assert_eq!(l.method, ProbeMethod::Icmp);

        ctx.set_gateway(None);
        let Ok(Reading::Latency(l)) = c.collect() else {
            panic!()
        };
        assert!(l.gateway.is_none());
    }

    #[test]
    fn offline_internet_shows_full_loss() {
        let p = FakeProber {
            icmp: Mutex::new(vec![Ok(None)]),
            tcp: Mutex::new(vec![None]),
        };
        let mut c = LatencyCollector::new(p, NetContext::default(), Ipv4Addr::new(1, 1, 1, 1), T);
        for _ in 0..4 {
            let _ = c.collect();
        }
        let i = c.snapshot().internet.unwrap();
        assert_eq!(i.loss_pct, 100.0);
        assert_eq!(i.median_ms, None);
        assert_eq!(c.snapshot().method, ProbeMethod::Icmp);
    }

    #[test]
    fn tcp_rtt_against_local_listener() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let rtt = tcp_connect_rtt(Ipv4Addr::LOCALHOST, port, Duration::from_secs(1));
        assert!(rtt.is_some());
        drop(l);
        // Closed port → RST → still a valid RTT. Not on Windows, which retries
        // refused connects for ~2 s and so outlasts the 1 s timeout.
        #[cfg(not(windows))]
        {
            let rtt = tcp_connect_rtt(Ipv4Addr::LOCALHOST, port, Duration::from_secs(1));
            assert!(rtt.is_some());
        }
    }
}
