// Widget settings, TypeScript twin of src-tauri/src/settings.rs; keep in sync.
import { DEFAULT_LATENCY, DEFAULT_RAM, type LatencyThresholds, type RamThresholds } from "./bands";
import type { RateUnit } from "./format";

export type WindowMode = "pinned" | "onTop" | "normal";

export interface Settings {
  /** IPv4 address probed for internet latency. */
  latencyTarget: string;
  latency: LatencyThresholds;
  ram: RamThresholds;
  rateUnit: RateUnit;
  windowMode: WindowMode;
  /** Card background opacity, 0.3 to 1. */
  opacity: number;
  startOnLogin: boolean;
}

export const DEFAULT_SETTINGS: Settings = {
  latencyTarget: "1.1.1.1",
  latency: { ...DEFAULT_LATENCY },
  ram: { ...DEFAULT_RAM },
  rateUnit: "bits",
  windowMode: "pinned",
  opacity: 0.85,
  startOnLogin: true,
};

export const SETTINGS_CHANGED_EVENT = "settings://changed";

const IPV4 = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;

/** Problems with `s`, keyed by field; empty when valid. Mirrors the Rust check. */
export function validate(s: Settings): Record<string, string> {
  const e: Record<string, string> = {};
  if (!IPV4.test(s.latencyTarget.trim())) e.latencyTarget = "Enter an IPv4 address, e.g. 1.1.1.1";
  const l = s.latency;
  if (!(l.amberMs > 0 && l.redMs > l.amberMs)) e.latency = "Red must be above amber, both above 0 ms";
  if (!(l.lossRedPct >= 0 && l.lossRedPct <= 100)) e.lossRedPct = "Loss must be 0–100%";
  const r = s.ram;
  if (!(r.amberPct > 0 && r.redPct > r.amberPct && r.redPct <= 100)) e.ram = "Red must be above amber, both 1–100%";
  if (!(r.commitRedPct > 0 && r.commitRedPct <= 100)) e.commitRedPct = "Commit must be 1–100%";
  if (!(s.opacity >= 0.3 && s.opacity <= 1)) e.opacity = "Opacity must be 30–100%";
  return e;
}
