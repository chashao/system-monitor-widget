//! Smoke test of the real collectors. Runs on the windows-latest CI runner;
//! compiled out elsewhere.
#![cfg(windows)]

use std::time::Duration;

use sysmon_core::collectors::{default_set, CollectorConfig};
use sysmon_core::snapshot::summary_line;
use sysmon_core::units::RateUnit;
use sysmon_core::Sampler;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_collectors_produce_a_snapshot() {
    let mut sampler = Sampler::new(default_set(&CollectorConfig::default()));
    let mut snap = sampler.tick().await;
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        snap = sampler.tick().await;
        println!("{}", summary_line(&snap, RateUnit::Bits));
    }
    println!("{}", serde_json::to_string_pretty(&snap).unwrap());

    let cpu = snap.cpu.as_ref().expect("cpu reading");
    assert!(!cpu.cores.is_empty());
    assert!((0.0..=100.0).contains(&cpu.total));

    let ram = snap.ram.as_ref().expect("ram reading");
    assert!(ram.used_bytes > 0 && ram.used_bytes <= ram.total_bytes);
    assert!(
        ram.commit_limit.is_some(),
        "commit charge via GlobalMemoryStatusEx"
    );

    let disks = snap.disks.as_ref().expect("disk reading");
    assert!(disks.iter().any(|d| d.mount.starts_with("C:")), "{disks:?}");

    let net = snap.net.as_ref().expect("net reading");
    assert!(
        net.online,
        "runner should have an active physical adapter: {net:?}"
    );

    // GPU and latency depend on the runner (no GPU, ICMP may be filtered):
    // they must either report or show a degraded row, never panic.
    assert!(snap.gpu.is_some() || snap.errors.contains_key("gpu"));
    assert!(snap.latency.is_some() || snap.errors.contains_key("latency"));
}
