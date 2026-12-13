// Colour banding, TypeScript twin of crates/core/src/bands.rs; keep in sync.

export type Band = "green" | "amber" | "red";

export interface RamThresholds {
  amberPct: number;
  redPct: number;
  commitRedPct: number;
}

export interface LatencyThresholds {
  amberMs: number;
  redMs: number;
  lossRedPct: number;
}

export const DEFAULT_RAM: RamThresholds = { amberPct: 75, redPct: 90, commitRedPct: 90 };
export const DEFAULT_LATENCY: LatencyThresholds = { amberMs: 40, redMs: 120, lossRedPct: 2 };

export function ramBand(usedPct: number, commitPct: number | null, t: RamThresholds): Band {
  if (usedPct > t.redPct || (commitPct !== null && commitPct > t.commitRedPct)) return "red";
  if (usedPct >= t.amberPct) return "amber";
  return "green";
}

/** `medianMs` null means no reply in the window: red. */
export function latencyBand(medianMs: number | null, lossPct: number, t: LatencyThresholds): Band {
  if (medianMs === null || medianMs > t.redMs || lossPct > t.lossRedPct) return "red";
  if (medianMs >= t.amberMs) return "amber";
  return "green";
}
