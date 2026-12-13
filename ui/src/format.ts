// TypeScript twin of crates/core/src/units.rs; keep the two in sync.

export type RateUnit = "bits" | "bytes";

function fmtNum(v: number): string {
  const a = Math.abs(v);
  if (a < 10) return v.toFixed(2);
  if (a < 100) return v.toFixed(1);
  return v.toFixed(0);
}

/** Auto-scaled rate (decimal prefixes) from bytes per second. */
export function formatRate(bytesPerSec: number, unit: RateUnit = "bits"): string {
  const suffixes =
    unit === "bits" ? ["b/s", "Kb/s", "Mb/s", "Gb/s"] : ["B/s", "KB/s", "MB/s", "GB/s"];
  let v = Math.max(0, unit === "bits" ? bytesPerSec * 8 : bytesPerSec);
  let i = 0;
  while (v >= 1000 && i < suffixes.length - 1) {
    v /= 1000;
    i++;
  }
  if (fmtNum(v) === "1000" && i < suffixes.length - 1) {
    v /= 1000;
    i++;
  }
  return i === 0 ? `${v.toFixed(0)} ${suffixes[0]}` : `${fmtNum(v)} ${suffixes[i]}`;
}

/** Binary sizes labelled GB/TB, like File Explorer. */
export function formatBytes(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return i === 0 ? `${bytes} B` : `${fmtNum(v)} ${units[i]}`;
}

export function pct(part: number, total: number): number {
  return total === 0 ? 0 : (part * 100) / total;
}

export function formatMs(ms: number | null): string {
  if (ms === null) return "— ms";
  return ms < 1 ? "<1 ms" : `${ms.toFixed(0)} ms`;
}
