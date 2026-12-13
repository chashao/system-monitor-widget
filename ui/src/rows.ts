// Pure Snapshot → row view. Kept free of DOM and Tauri so it can be unit tested.
import { type Band, latencyBand, ramBand } from "./bands";
import { formatBytes, formatMs, formatRate, pct, type RateUnit } from "./format";
import { DEFAULT_SETTINGS, type Settings } from "./settings";
import type { Snapshot } from "./types";

export type RowKey = "cpu" | "gpu" | "ram" | "net" | "latency" | "disks";
export type RowState = "warming" | "normal" | "degraded";

export interface RowView {
  state: RowState;
  headline: string;
  detail: string;
  /** Longer text for the row's hover tooltip. */
  title?: string;
  /** Colour band, for rows that have one (RAM, latency). */
  band?: Band;
}

export const ROW_KEYS: RowKey[] = ["cpu", "gpu", "ram", "net", "latency", "disks"];

const WARMING: RowView = { state: "warming", headline: "…", detail: "" };

function degraded(message: string): RowView {
  return { state: "degraded", headline: "—", detail: message, title: message };
}

export function rowView(
  s: Snapshot,
  key: RowKey,
  unit: RateUnit = "bits",
  settings: Settings = DEFAULT_SETTINGS,
): RowView {
  const err = s.errors[key];
  if (err) return degraded(err);

  switch (key) {
    case "cpu": {
      if (!s.cpu) return WARMING;
      return {
        state: "normal",
        headline: `${s.cpu.total.toFixed(0)}%`,
        detail: `${s.cpu.cores.length} logical cores`,
      };
    }
    case "gpu": {
      if (!s.gpu) return WARMING;
      const g = s.gpu;
      return {
        state: "normal",
        headline: `${g.utilPct.toFixed(0)}%`,
        detail: `${g.engine} · VRAM ${formatBytes(g.vramUsedBytes)} / ${formatBytes(g.vramTotalBytes)}`,
        title: g.name ? `${g.name}, busiest engine: ${g.engine}` : undefined,
      };
    }
    case "ram": {
      if (!s.ram) return WARMING;
      const r = s.ram;
      const usedPct = pct(r.usedBytes, r.totalBytes);
      let detail = `${formatBytes(r.usedBytes)} / ${formatBytes(r.totalBytes)}`;
      let commitPct: number | null = null;
      let title: string | undefined;
      if (r.commitUsed !== null && r.commitLimit !== null) {
        commitPct = pct(r.commitUsed, r.commitLimit);
        detail += ` · commit ${commitPct.toFixed(0)}%`;
        title = `Commit charge ${formatBytes(r.commitUsed)} of ${formatBytes(r.commitLimit)}`;
      }
      return {
        state: "normal",
        headline: `${usedPct.toFixed(0)}%`,
        detail,
        title,
        band: ramBand(usedPct, commitPct, settings.ram),
      };
    }
    case "net": {
      if (!s.net) return WARMING;
      const n = s.net;
      if (!n.online) return { state: "degraded", headline: "Offline", detail: "No active adapter" };
      return {
        state: "normal",
        headline: `↓ ${formatRate(n.rxBps, unit)}`,
        detail: `↑ ${formatRate(n.txBps, unit)} · ${n.adapter ?? "?"}`,
        title: "Double-click to switch between bits and bytes",
      };
    }
    case "latency": {
      if (!s.latency) return WARMING;
      const l = s.latency;
      const inet = l.internet;
      const gw = l.gateway;
      const badge = l.method === "tcp" ? "TCP" : "ICMP";
      if (!inet || inet.medianMs === null) {
        return {
          state: "degraded",
          headline: inet ? "Unreachable" : "— ms",
          detail: `${badge} · loss ${inet ? inet.lossPct.toFixed(0) : 100}%`,
          band: "red",
        };
      }
      const jitter = inet.jitterMs === null ? "—" : inet.jitterMs.toFixed(0);
      const gwText = gw ? `gw ${formatMs(gw.medianMs)}` : "no gateway";
      return {
        state: "normal",
        headline: formatMs(inet.medianMs),
        detail: `${badge} · ±${jitter} ms · loss ${inet.lossPct.toFixed(0)}% · ${gwText}`,
        title: `Median round trip to ${inet.target} over the last 30 probes`,
        band: latencyBand(inet.medianMs, inet.lossPct, settings.latency),
      };
    }
    case "disks": {
      if (!s.disks) return WARMING;
      if (s.disks.length === 0) return { state: "normal", headline: "—", detail: "No fixed volumes" };
      const first = s.disks[0];
      const all = s.disks
        .map(
          (d) =>
            `${d.mount} ${formatBytes(Math.max(0, d.totalBytes - d.usedBytes))} free of ${formatBytes(d.totalBytes)}`,
        )
        .join(" · ");
      return {
        state: "normal",
        headline: `${pct(first.usedBytes, first.totalBytes).toFixed(0)}%`,
        detail: all,
        title: all,
      };
    }
  }
}

/** The value a row records in its 60 s history, or null for a gap. */
export function seriesValue(s: Snapshot, key: Exclude<RowKey, "disks">): number | null {
  if (s.errors[key]) return null;
  switch (key) {
    case "cpu":
      return s.cpu ? s.cpu.total : null;
    case "gpu":
      return s.gpu ? s.gpu.utilPct : null;
    case "ram":
      return s.ram ? pct(s.ram.usedBytes, s.ram.totalBytes) : null;
    case "net":
      return s.net && s.net.online ? s.net.rxBpsRaw : null;
    case "latency":
      return s.latency?.internet?.medianMs ?? null;
  }
}

/** Per-volume used percentage, for the disk bars. */
export function diskBars(s: Snapshot, limit = 3): { mount: string; usedPct: number }[] {
  return (s.disks ?? []).slice(0, limit).map((d) => ({ mount: d.mount, usedPct: pct(d.usedBytes, d.totalBytes) }));
}
