// Pure Snapshot → row text. Kept free of DOM and Tauri so it can be unit tested.
import { formatBytes, formatMs, formatRate, pct, type RateUnit } from "./format";
import type { Snapshot } from "./types";

export type RowKey = "cpu" | "gpu" | "ram" | "net" | "latency" | "disks";
export type RowState = "warming" | "normal" | "degraded";

export interface RowView {
  state: RowState;
  headline: string;
  detail: string;
}

export const ROW_KEYS: RowKey[] = ["cpu", "gpu", "ram", "net", "latency", "disks"];

const WARMING: RowView = { state: "warming", headline: "…", detail: "" };

function degraded(message: string): RowView {
  return { state: "degraded", headline: "—", detail: message };
}

export function rowView(s: Snapshot, key: RowKey, unit: RateUnit = "bits"): RowView {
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
      };
    }
    case "ram": {
      if (!s.ram) return WARMING;
      const r = s.ram;
      let detail = `${formatBytes(r.usedBytes)} / ${formatBytes(r.totalBytes)}`;
      if (r.commitUsed !== null && r.commitLimit !== null) {
        detail += ` · commit ${formatBytes(r.commitUsed)} / ${formatBytes(r.commitLimit)}`;
      }
      return { state: "normal", headline: `${pct(r.usedBytes, r.totalBytes).toFixed(0)}%`, detail };
    }
    case "net": {
      if (!s.net) return WARMING;
      const n = s.net;
      if (!n.online) return { state: "degraded", headline: "Offline", detail: "No active adapter" };
      return {
        state: "normal",
        headline: `↓ ${formatRate(n.rxBps, unit)}`,
        detail: `↑ ${formatRate(n.txBps, unit)} · ${n.adapter ?? "?"}`,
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
        };
      }
      const jitter = inet.jitterMs === null ? "—" : inet.jitterMs.toFixed(0);
      const gwText = gw ? `gw ${formatMs(gw.medianMs)}` : "no gateway";
      return {
        state: "normal",
        headline: formatMs(inet.medianMs),
        detail: `${badge} · ±${jitter} ms · loss ${inet.lossPct.toFixed(0)}% · ${gwText}`,
      };
    }
    case "disks": {
      if (!s.disks) return WARMING;
      if (s.disks.length === 0) return { state: "normal", headline: "—", detail: "No fixed volumes" };
      const first = s.disks[0];
      return {
        state: "normal",
        headline: `${pct(first.usedBytes, first.totalBytes).toFixed(0)}%`,
        detail: s.disks
          .map(
            (d) =>
              `${d.mount} ${formatBytes(Math.max(0, d.totalBytes - d.usedBytes))} free of ${formatBytes(d.totalBytes)}`,
          )
          .join(" · "),
      };
    }
  }
}
