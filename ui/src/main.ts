// Widget window (milestone 3): live numbers, 60 s sparklines, colour bands,
// settings and a native context menu.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { formatMs, formatRate } from "./format";
import { History, niceMax, sparkIndexAt, sparkPaths } from "./history";
import { diskBars, ROW_KEYS, type RowKey, rowView, seriesValue } from "./rows";
import { DEFAULT_SETTINGS, type Settings, SETTINGS_CHANGED_EVENT } from "./settings";
import { SNAPSHOT_EVENT, type Snapshot } from "./types";

type SparkKey = Exclude<RowKey, "disks">;
const SPARK_KEYS: SparkKey[] = ["cpu", "gpu", "ram", "net", "latency"];
const SPARK_W = 120;
const SPARK_H = 14;

let settings: Settings = { ...DEFAULT_SETTINGS };
let last: Snapshot | null = null;
const histories = new Map<SparkKey, History>(SPARK_KEYS.map((k) => [k, new History()]));
const txHistory = new History();

/** Fixed ceilings for percentages; auto-scaled ceilings for rates and latency. */
function sparkMax(key: SparkKey): number {
  switch (key) {
    case "cpu":
    case "gpu":
    case "ram":
      return 100;
    case "net":
      return niceMax(Math.max(histories.get("net")!.max(), txHistory.max()), 125_000); // ≥ 1 Mb/s
    case "latency":
      return niceMax(histories.get("latency")!.max(), 50);
  }
}

function hoverText(key: SparkKey, value: number | null, ts: number): string {
  const time = new Date(ts).toLocaleTimeString();
  if (value === null) return `${time}: no reading`;
  switch (key) {
    case "net":
      return `${time}: ↓ ${formatRate(value, settings.rateUnit)}`;
    case "latency":
      return `${time}: ${formatMs(value)}`;
    default:
      return `${time}: ${value.toFixed(0)}%`;
  }
}

function rowEl(key: RowKey): HTMLElement | null {
  return document.querySelector<HTMLElement>(`[data-metric="${key}"]`);
}

function drawSparks(): void {
  for (const key of SPARK_KEYS) {
    const svg = rowEl(key)?.querySelector<SVGSVGElement>('[data-field="spark"]');
    if (!svg) continue;
    const max = sparkMax(key);
    const p = sparkPaths(histories.get(key)!.toArray(), SPARK_W, SPARK_H, max);
    svg.querySelector(".line")!.setAttribute("d", p.line);
    svg.querySelector(".area")!.setAttribute("d", p.area);
    if (key === "net") {
      svg.querySelector(".line2")!.setAttribute("d", sparkPaths(txHistory.toArray(), SPARK_W, SPARK_H, max).line);
    }
  }
}

function drawDisks(s: Snapshot): void {
  const box = rowEl("disks")?.querySelector<HTMLElement>('[data-field="bars"]');
  if (!box) return;
  const bars = diskBars(s);
  box.replaceChildren(
    ...bars.map((b) => {
      const track = document.createElement("div");
      track.className = "bar";
      track.title = `${b.mount} ${b.usedPct.toFixed(0)}% used`;
      const fill = document.createElement("div");
      fill.className = "fill";
      fill.style.width = `${Math.min(100, Math.max(0, b.usedPct)).toFixed(1)}%`;
      track.append(fill);
      return track;
    }),
  );
}

function render(s: Snapshot): void {
  for (const key of ROW_KEYS) {
    const row = rowEl(key);
    if (!row) continue;
    const view = rowView(s, key, settings.rateUnit, settings);
    row.dataset.state = view.state;
    if (view.band) row.dataset.band = view.band;
    else delete row.dataset.band;
    row.querySelector<HTMLElement>('[data-field="headline"]')!.textContent = view.headline;
    const detail = row.querySelector<HTMLElement>('[data-field="detail"]')!;
    detail.textContent = view.detail;
    row.dataset.title = view.title ?? view.detail;
    if (!row.matches(":hover")) row.title = row.dataset.title;
  }
  drawSparks();
  drawDisks(s);
}

function record(s: Snapshot): void {
  for (const key of SPARK_KEYS) histories.get(key)!.push(seriesValue(s, key), s.ts);
  txHistory.push(s.net && s.net.online && !s.errors.net ? s.net.txBpsRaw : null, s.ts);
}

function applySettings(next: Settings): void {
  settings = next;
  document.documentElement.style.setProperty("--card-alpha", String(next.opacity));
  if (last) render(last);
}

// Hover a sparkline row to see the value at that moment.
for (const key of SPARK_KEYS) {
  const row = rowEl(key);
  const svg = row?.querySelector<SVGSVGElement>('[data-field="spark"]');
  if (!row || !svg) continue;
  row.addEventListener("mousemove", (e) => {
    const box = svg.getBoundingClientRect();
    const h = histories.get(key)!;
    if (e.clientX < box.left) {
      row.title = row.dataset.title ?? "";
      return;
    }
    const i = sparkIndexAt(e.clientX - box.left, box.width, h.length);
    const point = i === null ? undefined : h.at(i);
    row.title = point ? hoverText(key, point.value, point.ts) : (row.dataset.title ?? "");
  });
  row.addEventListener("mouseleave", () => {
    row.title = row.dataset.title ?? "";
  });
}

const card = document.getElementById("card")!;

// Drag anywhere on the card (left button). The position is saved by
// tauri-plugin-window-state.
card.addEventListener("mousedown", (e) => {
  if (e.button !== 0 || e.detail > 1) return;
  if ((e.target as Element).closest("#close")) return; // don't start a drag on the close button
  void getCurrentWindow().startDragging();
});

// Close button: quits the whole widget process (not just hides the window).
document.getElementById("close")?.addEventListener("click", () => {
  void invoke("quit_app").catch((e) => console.error("quit_app", e));
});

// Double-click the network row to switch between bits and bytes (saved).
rowEl("net")?.addEventListener("dblclick", () => {
  const next: Settings = { ...settings, rateUnit: settings.rateUnit === "bits" ? "bytes" : "bits" };
  applySettings(next);
  void invoke("save_settings", { settings: next }).catch((e) => console.error("save_settings", e));
});

// Right-click opens the native menu: Settings, Always on top, Hide, Quit.
window.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  void invoke("show_context_menu").catch((err) => console.error("show_context_menu", err));
});

void listen<Snapshot>(SNAPSHOT_EVENT, (event) => {
  last = event.payload;
  record(event.payload);
  render(event.payload);
});

void listen<Settings>(SETTINGS_CHANGED_EVENT, (event) => applySettings(event.payload));

void invoke<Settings>("get_settings")
  .then(applySettings)
  .catch((e) => console.error("get_settings", e));
