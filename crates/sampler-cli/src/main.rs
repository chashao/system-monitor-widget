//! Milestone 1 "sampler spike": runs the real collectors and prints one
//! snapshot per second, so accuracy can be checked against Task Manager and
//! the sampler's own footprint measured (`--bench`).

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use sysinfo::{get_current_pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};
use sysmon_core::collectors::{default_set, CollectorConfig};
use sysmon_core::fake::DemoCollector;
use sysmon_core::snapshot::summary_line;
use sysmon_core::units::{format_bytes, RateUnit};
use sysmon_core::Sampler;

const USAGE: &str = "\
sampler-cli — print a system metrics snapshot every second

USAGE: sampler-cli [OPTIONS]

OPTIONS:
    --json            Print each snapshot as JSON (the UI event payload)
    --bytes           Show network rates in bytes/s instead of bits/s
    --count <N>       Stop after N snapshots
    --target <IPv4>   Internet latency target (default 1.1.1.1)
    --fake            Use demo collectors instead of real hardware
    --bench           Every 10 s, log this process's own CPU % and RSS
    -h, --help        Show this help
";

struct Args {
    json: bool,
    unit: RateUnit,
    count: Option<u64>,
    target: Ipv4Addr,
    fake: bool,
    bench: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        json: false,
        unit: RateUnit::Bits,
        count: None,
        target: Ipv4Addr::new(1, 1, 1, 1),
        fake: false,
        bench: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => a.json = true,
            "--bytes" => a.unit = RateUnit::Bytes,
            "--fake" => a.fake = true,
            "--bench" => a.bench = true,
            "--count" => {
                let v = it.next().ok_or("--count needs a value")?;
                a.count = Some(v.parse().map_err(|_| format!("bad --count: {v}"))?);
            }
            "--target" => {
                let v = it.next().ok_or("--target needs an IPv4 address")?;
                a.target = v.parse().map_err(|_| format!("bad --target: {v}"))?;
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}\n\n{USAGE}")),
        }
    }
    Ok(a)
}

/// Logs this process's CPU and memory (the success-criteria check).
struct Bench {
    sys: System,
    pid: sysinfo::Pid,
    last: Instant,
}

impl Bench {
    fn new() -> Option<Self> {
        Some(Self {
            sys: System::new_with_specifics(RefreshKind::nothing()).ok()?,
            pid: get_current_pid().ok()?,
            last: Instant::now(),
        })
    }

    fn maybe_log(&mut self) {
        let kind = ProcessRefreshKind::nothing().with_cpu().with_memory();
        self.sys
            .refresh_processes_specifics(ProcessesToUpdate::Some(&[self.pid]), false, kind);
        if self.last.elapsed() < Duration::from_secs(10) {
            return;
        }
        self.last = Instant::now();
        if let Some(p) = self.sys.process(self.pid) {
            let cores = self.sys.cpus().len().max(1) as f32;
            eprintln!(
                "[bench] cpu {:.2}% of one core ({:.2}% of machine), rss {}",
                p.cpu_usage(),
                p.cpu_usage() / cores,
                format_bytes(p.memory())
            );
        }
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    let collectors = if args.fake {
        DemoCollector::set()
    } else {
        default_set(&CollectorConfig {
            latency_target: args.target,
            ..Default::default()
        })
    };
    let mut sampler = Sampler::new(collectors);
    let mut bench = if args.bench { Bench::new() } else { None };
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut printed = 0u64;
    loop {
        interval.tick().await;
        let snap = sampler.tick().await;
        if args.json {
            match serde_json::to_string(&snap) {
                Ok(j) => println!("{j}"),
                Err(e) => eprintln!("serialize failed: {e}"),
            }
        } else {
            println!("{}", summary_line(&snap, args.unit));
        }
        if let Some(b) = bench.as_mut() {
            b.maybe_log();
        }
        printed += 1;
        if args.count.is_some_and(|n| printed >= n) {
            break;
        }
    }
}
