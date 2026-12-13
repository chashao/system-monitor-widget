# System monitor widget

A small, always-visible **Windows 11 desktop widget** that shows CPU, GPU, RAM,
network throughput, network latency and disk space, refreshed every second.
It's built with **Tauri 2**: a Rust sampler reads the metrics and a plain
TypeScript + SVG front end draws them (no chart library).

> **Status: v0.2.0.** All four milestones are implemented. The Windows build
> and automated tests pass in CI; the [manual test pass](docs/manual-test.md)
> on a real PC is the remaining release step.

## Milestones

| # | Milestone | Status |
|---|-----------|--------|
| 1 | **Sampler spike**: Rust CLI printing every metric once per second; measures its own footprint (`--bench`) | ✅ Done |
| 2 | **Widget shell**: frameless, transparent, pinned to the desktop, draggable, remembers its position; tray icon with Show/Hide/Settings/Quit and a live tooltip | ✅ Done |
| 3 | **Full UI**: 60 s sparklines with hover values, disk bars, RAM and latency colour bands, degraded states, right-click menu (Settings, Always on top, Hide, Quit), Settings window with stored settings | ✅ Done (per-core bars still to come) |
| 4 | **Hardening and release**: interface/route change notifications, drive arrival/removal (WM_DEVICECHANGE), collector back-off, rotating log files, start on login, per-user installers with an uninstall clean-up hook, [manual test checklist](docs/manual-test.md) | ✅ Done (manual pass pending) |

### Not yet done (planned)
- Per-core CPU bars (click the CPU row) (M3 follow-up).
- Settings for probe method, adapter selection, volumes shown and GPU choice; they use the design-doc defaults for now.
- A removed drive disappears at once instead of greying out for 60 s first.
- Mica/Acrylic (`window-vibrancy`) and click-through mode.
- Auto-update (`tauri-plugin-updater`, planned for v1.1).

## Metrics

| Metric | Source | Refresh |
|--------|--------|---------|
| CPU (total + per core) | `sysinfo` (`refresh_cpu_usage`); the first reading is discarded | 1 s |
| GPU (busiest engine type, dedicated VRAM) | PDH wildcard counters `\GPU Engine(*)\Utilization Percentage` and `\GPU Adapter Memory(*)\Dedicated Usage`; adapter and total VRAM from DXGI `GetDesc1`; picks the adapter with the most VRAM | 1 s |
| RAM (in use = total − available; commit charge) | `sysinfo` plus `GlobalMemoryStatusEx` | 1 s |
| Network throughput | IP Helper: default routes (`GetIpForwardTable2`) → lowest-metric **physical** adapter, counters from `GetIfEntry2`. VPN tunnels, loopback and Hyper-V/WSL switches are always excluded. Δbytes/Δt on `Instant`; negative deltas dropped; 3-sample EMA for the headline, raw values for the sparkline | 1 s |
| Latency (gateway + 1.1.1.1) | `IcmpSendEcho2` (no admin rights), 1 s timeout, falls back to a TCP connect on port 443 when ICMP looks blocked; rolling 30 probes → median, jitter, loss % | 2 s |
| Disks (fixed volumes) | `sysinfo::Disks` | 30 s |

## Build and run (Windows 11 x64)

Prerequisites: [Rust](https://rustup.rs) (stable, MSVC toolchain), Node.js 22+,
and the [Tauri 2 Windows prerequisites](https://v2.tauri.app/start/prerequisites/)
(Microsoft C++ Build Tools; WebView2 ships with Windows 11).

```powershell
npm ci

# Milestone 1: sampler spike
cargo run --release -p sampler-cli               # one line per second
cargo run --release -p sampler-cli -- --json     # the UI event payload
cargo run --release -p sampler-cli -- --bench    # also log own CPU % / RSS every 10 s
cargo run --release -p sampler-cli -- --help

# Milestone 2: the widget
npm run tauri dev       # dev mode with hot reload (Vite on :1420)
npm run tauri build     # MSI + NSIS installers in target/release/bundle/
```

Tests:

```powershell
cargo test --workspace   # pure logic, plus a real-collector smoke test on Windows
npm test                 # UI formatting and row logic (Vitest)
```

The `sysmon-core` crate builds and tests on Linux and macOS too. Windows-only
code sits behind `#[cfg(windows)]`, with stubs elsewhere: GPU reports
"Not available", latency uses TCP only and there is no commit charge. You can
also run `sampler-cli --fake` for demo data.

## Architecture

```
crates/core      sysmon-core: everything that isn't UI
  collector.rs     Collector trait → Result<Reading, CollectorError>
  sampler.rs       one tokio loop; per-collector schedule; back-off 1→5→30 s
                   after 3 failures; one batched Snapshot per tick
  collectors/      cpu, gpu, memory, network, latency, disk (Win32 behind cfg)
  snapshot.rs      serde types for the `metrics://snapshot` event + tray tooltip
  rate.rs rtt.rs units.rs bands.rs backoff.rs gpu_math.rs adapter.rs
                   pure, unit-tested math
  fake.rs          scripted and demo collectors
crates/sampler-cli  milestone 1 CLI
src-tauri        Tauri 2 app: window pinning (SetWindowPos HWND_BOTTOM, re-applied
                 on focus loss), tray, plugins (window-state, store, autostart)
ui/              Vite + TypeScript front end; renders one snapshot per second
```

How it works:

- **One loop.** A single tokio interval drives every collector. A collector
  that is due runs on `spawn_blocking`. The tick waits up to 250 ms, merges
  whatever has finished and emits one snapshot. A slow probe, such as ICMP
  waiting on its timeout, lands on a later tick instead of stalling the loop.
  Slow collectors (disks every 30 s) skip ticks rather than run their own timers.
- **Degraded rows.** When a collector fails, only its row changes: the field
  becomes `null` and `errors[name]` explains why. A `null` field with no error
  means the metric is still warming up.
- **Hidden mode.** While the widget is hidden from the tray, the sampler drops
  to 5 s ticks and keeps updating the tray tooltip.

Snapshot (one event per tick, about 1 KB):

```json
{
  "ts": 1765657200123,
  "cpu": { "total": 23.4, "cores": [18.0, 31.2] },
  "gpu": { "utilPct": 12.5, "engine": "3D", "vramUsedBytes": 2147483648, "vramTotalBytes": 12884901888, "name": "…" },
  "ram": { "usedBytes": 13958643712, "totalBytes": 34359738368, "commitUsed": 19327352832, "commitLimit": 39728447488 },
  "net": { "adapter": "Wi-Fi", "rxBps": 6025000, "txBps": 387500, "rxBpsRaw": 6000000, "txBpsRaw": 400000, "online": true },
  "latency": { "method": "icmp",
               "gateway":  { "target": "192.168.1.1", "method": "icmp", "medianMs": 3, "jitterMs": 1, "lossPct": 0 },
               "internet": { "target": "1.1.1.1", "method": "icmp", "medianMs": 14, "jitterMs": 2, "lossPct": 0 } },
  "disks": [{ "mount": "C:\\", "usedBytes": 612000000000, "totalBytes": 1000000000000 }],
  "errors": {}
}
```

Network rates are in **bytes per second**. The UI shows bits by default;
double-click the network row to switch to bytes (the choice is saved).

### Logs

Logs go to `%LOCALAPPDATA%\SysWidget\logs\syswidget.<date>.log`, one file a
day, 7 days kept. Tray › **Open log folder** opens it. Set `RUST_LOG` (for
example `RUST_LOG=debug`) to change the level.

### Install and uninstall

`SysWidget_<version>_x64-setup.exe` (NSIS) installs per user, without admin
rights, and adds a Start menu shortcut. The `.msi` is also built. Uninstalling
the NSIS build also removes the "Start on login" registry entry
(`src-tauri/windows/hooks.nsh`).

### Closing the widget

Point at the card and click the **×** in its top-right corner to quit the
widget completely. **Quit** in the right-click and tray menus does the same.
**Hide** only hides the card; the program keeps running in the tray.

### Settings

Right-click the widget (or use the tray menu) and choose **Settings…**. Settings
are stored as JSON in the app data folder (`settings.json`, via
`tauri-plugin-store`) and apply immediately: latency target (restarts the
sampler), RAM and latency colour thresholds, network units, window mode
(pinned to desktop, always on top, normal), card opacity, and start on login.
Invalid or unreadable stored settings fall back to the defaults.

### Notes and deviations from the design doc

- **Code layout.** The collectors and sampler live in a separate `sysmon-core`
  crate, not in `src-tauri/src/collectors/`. This lets the CLI and the tests
  share them without pulling in Tauri.
- **Choosing the active adapter.** It is picked from the IPv4 default-route
  table, not from `GetBestRoute2`. This makes "lowest-metric non-tunnel
  interface with a gateway" explicit, so a VPN never wins.
- **Switching bits and bytes.** The network row uses a double-click, because a
  single press starts a window drag.

## License

MIT. See [LICENSE](LICENSE).
