import { describe, expect, it } from "vitest";
import { diskBars, rowView, seriesValue } from "./rows";
import { DEFAULT_SETTINGS } from "./settings";
import type { Snapshot } from "./types";

const empty: Snapshot = {
  ts: 0,
  cpu: null,
  gpu: null,
  ram: null,
  net: null,
  latency: null,
  disks: null,
  errors: {},
};

describe("rowView", () => {
  it("shows warming up before the first reading", () => {
    expect(rowView(empty, "cpu").state).toBe("warming");
  });

  it("shows degraded rows from errors", () => {
    const v = rowView({ ...empty, errors: { gpu: "Not available: no WDDM 2" } }, "gpu");
    expect(v.state).toBe("degraded");
    expect(v.detail).toContain("Not available");
  });

  it("formats normal rows", () => {
    const s: Snapshot = {
      ...empty,
      cpu: { total: 23.4, cores: [18, 31.2] },
      net: { adapter: "Wi-Fi", rxBps: 6_025_000, txBps: 387_500, rxBpsRaw: 0, txBpsRaw: 0, online: true },
      disks: [{ mount: "C:\\", usedBytes: 612_000_000_000, totalBytes: 1_000_000_000_000 }],
    };
    expect(rowView(s, "cpu").headline).toBe("23%");
    expect(rowView(s, "net").headline).toBe("↓ 48.2 Mb/s");
    expect(rowView(s, "net", "bytes").headline).toBe("↓ 6.03 MB/s");
    expect(rowView(s, "disks").headline).toBe("61%");
  });

  it("shows offline and unreachable states", () => {
    const s: Snapshot = {
      ...empty,
      net: { adapter: null, rxBps: 0, txBps: 0, rxBpsRaw: 0, txBpsRaw: 0, online: false },
      latency: {
        method: "tcp",
        gateway: null,
        internet: { target: "1.1.1.1", method: "tcp", medianMs: null, jitterMs: null, lossPct: 100 },
      },
    };
    expect(rowView(s, "net").headline).toBe("Offline");
    const l = rowView(s, "latency");
    expect(l.headline).toBe("Unreachable");
    expect(l.detail).toContain("TCP");
    expect(l.detail).toContain("loss 100%");
  });

  it("keeps the memory detail short and puts commit sizes in the tooltip", () => {
    const GB = 1024 ** 3;
    const s: Snapshot = {
      ...empty,
      ram: { usedBytes: 15.2 * GB, totalBytes: 31.8 * GB, commitUsed: 27.3 * GB, commitLimit: 40 * GB },
    };
    const v = rowView(s, "ram");
    expect(v.headline).toBe("48%");
    expect(v.detail).toBe("15.2 GB / 31.8 GB · commit 68%");
    expect(v.detail.length).toBeLessThanOrEqual(32);
    expect(v.title).toBe("Commit charge 27.3 GB of 40.0 GB");
    expect(v.band).toBe("green");
  });

  it("bands RAM and latency with the configured thresholds", () => {
    const GB = 1024 ** 3;
    const ram: Snapshot = { ...empty, ram: { usedBytes: 28 * GB, totalBytes: 32 * GB, commitUsed: null, commitLimit: null } };
    expect(rowView(ram, "ram").band).toBe("amber");
    const strict = { ...DEFAULT_SETTINGS, ram: { amberPct: 50, redPct: 80, commitRedPct: 90 } };
    expect(rowView(ram, "ram", "bits", strict).band).toBe("red");

    const lat = (ms: number, loss = 0): Snapshot => ({
      ...empty,
      latency: {
        method: "icmp",
        gateway: null,
        internet: { target: "1.1.1.1", method: "icmp", medianMs: ms, jitterMs: 1, lossPct: loss },
      },
    });
    expect(rowView(lat(8), "latency").band).toBe("green");
    expect(rowView(lat(60), "latency").band).toBe("amber");
    expect(rowView(lat(8, 5), "latency").band).toBe("red");
    expect(rowView(empty, "cpu").band).toBeUndefined();
  });

  it("records history values and gaps", () => {
    const s: Snapshot = {
      ...empty,
      cpu: { total: 23.4, cores: [] },
      net: { adapter: "Wi-Fi", rxBps: 1, txBps: 1, rxBpsRaw: 500, txBpsRaw: 20, online: true },
      errors: { gpu: "Not available" },
    };
    expect(seriesValue(s, "cpu")).toBe(23.4);
    expect(seriesValue(s, "net")).toBe(500);
    expect(seriesValue(s, "gpu")).toBeNull();
    expect(seriesValue(s, "latency")).toBeNull();
  });

  it("builds disk bars for at most three volumes", () => {
    const d = (m: string) => ({ mount: m, usedBytes: 25, totalBytes: 100 });
    const s: Snapshot = { ...empty, disks: [d("C:\\"), d("D:\\"), d("E:\\"), d("F:\\")] };
    const bars = diskBars(s);
    expect(bars).toHaveLength(3);
    expect(bars[0].usedPct).toBe(25);
  });
});
