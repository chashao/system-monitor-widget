# Manual test pass (Windows 11)

Run this on a real PC before calling a build releasable. GitHub's Windows
runners have no GPU, block ping and can't plug in cables, so these checks only
happen here. Note the build (run ID or version) at the top of your results.

Build under test: ____________   Date: ____________   PC: ____________

## 1. Install and first start

- [ ] Run `SysWidget_<version>_x64-setup.exe`. It installs **without** an admin prompt.
- [ ] A **SysWidget** shortcut appears in the Start menu.
- [ ] The widget appears within 2 s, showing "…" briefly, then numbers in every row.
- [ ] The widget has no taskbar button and doesn't show in Alt+Tab.
- [ ] A tray icon appears; hovering it shows CPU, GPU, RAM, network and latency.
- [ ] `%LOCALAPPDATA%\SysWidget\logs` has a `syswidget.<date>.log` with a "SysWidget starting" line.

## 2. Accuracy (side by side with Task Manager › Performance)

| Load | CPU within ±3 pts | GPU within ±3 pts | RAM within ±3 pts | Throughput within ±5% |
| --- | --- | --- | --- | --- |
| Idle | [ ] | [ ] | [ ] | [ ] |
| CPU stress (Prime95 or `stress-ng` in WSL) | [ ] | — | [ ] | — |
| Large download | — | — | — | [ ] |
| GPU load (game or 3D benchmark) | — | [ ] | — | — |

- [ ] Latency headline is close to `ping -t 1.1.1.1` (median over ~30 s).
- [ ] Disk row matches File Explorer › This PC for each fixed drive.

## 3. Footprint

- [ ] Leave it running 10 minutes. In Task Manager › Details, `sysmon-widget.exe`
      plus its `msedgewebview2.exe` children average **< 1% CPU** and **< 120 MB** memory in total.

## 4. Network changes (each should update within about 2 s)

- [ ] Unplug Ethernet while on Wi-Fi too: the network row switches to **Wi-Fi**, no spike in the sparkline.
- [ ] Plug Ethernet back in: it switches back to **Ethernet**.
- [ ] Turn Wi-Fi off with no cable: network shows **Offline**, latency goes red with "— ms".
- [ ] Turn Wi-Fi back on: numbers return without restarting the widget.
- [ ] Connect the work VPN: the network row **stays on the physical adapter**; the gateway (`gw`) value doesn't change to the VPN's.
- [ ] Block outbound ICMP in Windows Defender Firewall: within ~10 s (3 lost pings) the latency badge changes **ICMP → TCP** and keeps reporting. It retries ICMP every 5 minutes. Remove the rule afterwards.

## 5. Drives

- [ ] Plug in an external drive that Windows treats as fixed (most USB hard disks): it appears in the Disks row within ~2 s.
- [ ] Eject it: it disappears within ~2 s.
- [ ] (USB sticks and SD cards count as removable and are hidden by design.)

## 6. Window and display

- [ ] Drag the card somewhere else; quit and restart: it comes back in the same place.
- [ ] Pinned mode (default): other windows cover the widget; minimizing them shows it again on the desktop. Clicking the widget doesn't bring it in front of them.
- [ ] Right-click › **Always on top**: the widget stays above other windows. Toggle it off again.
- [ ] Change display scaling (100% → 150%) and move the widget between monitors with different scaling: text stays sharp, layout intact.
- [ ] Switch Windows between light and dark mode: the card follows.
- [ ] Sleep the PC for a minute and wake it: numbers resume within a few seconds; no gap longer than the sleep in the sparklines afterwards.

## 7. Menus, settings and closing

- [ ] Point at the card: the **×** appears in the top-right; clicking it quits (tray icon disappears, no `sysmon-widget.exe` in Task Manager).
- [ ] Right-click › **Hide**: card hidden, tray icon remains; tray › **Show** brings it back.
- [ ] Tray › **Open log folder** opens `%LOCALAPPDATA%\SysWidget\logs`.
- [ ] Settings: set the latency target to `8.8.8.8` → latency keeps reporting (row re-warms briefly).
- [ ] Settings: type `example.com` as the target → an error appears and nothing is saved.
- [ ] Settings: change opacity, units and thresholds → the card updates immediately; restart → the changes are kept.
- [ ] Settings: untick **Start on login**, sign out and back in → the widget doesn't start. Tick it again → it starts at sign-in.

## 8. Upgrade and uninstall

- [ ] Install the next version over this one: settings and position are kept, only one widget runs.
- [ ] Uninstall from Settings › Apps: the widget closes, the Start menu entry is gone, and
      `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` has no **SysWidget** value.

## Results

Failures (what, steps, log excerpt from `%LOCALAPPDATA%\SysWidget\logs`):

-
