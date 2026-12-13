// Mirrors crates/core/src/snapshot.rs (camelCase JSON). Byte rates are bytes/s.

export type ProbeMethod = "icmp" | "tcp";

export interface CpuSnap {
  total: number;
  cores: number[];
}

export interface GpuSnap {
  utilPct: number;
  engine: string;
  vramUsedBytes: number;
  vramTotalBytes: number;
  name: string;
}

export interface RamSnap {
  usedBytes: number;
  totalBytes: number;
  commitUsed: number | null;
  commitLimit: number | null;
}

export interface NetSnap {
  adapter: string | null;
  rxBps: number;
  txBps: number;
  rxBpsRaw: number;
  txBpsRaw: number;
  online: boolean;
}

export interface ProbeStats {
  target: string;
  method: ProbeMethod | null;
  medianMs: number | null;
  jitterMs: number | null;
  lossPct: number;
}

export interface LatencySnap {
  method: ProbeMethod;
  gateway: ProbeStats | null;
  internet: ProbeStats | null;
}

export interface DiskSnap {
  mount: string;
  usedBytes: number;
  totalBytes: number;
}

export interface Snapshot {
  ts: number;
  cpu: CpuSnap | null;
  gpu: GpuSnap | null;
  ram: RamSnap | null;
  net: NetSnap | null;
  latency: LatencySnap | null;
  disks: DiskSnap[] | null;
  errors: Record<string, string>;
}

export const SNAPSHOT_EVENT = "metrics://snapshot";
