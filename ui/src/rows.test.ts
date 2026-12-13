import { describe, expect, it } from "vitest";
import { rowView } from "./rows";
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
});
