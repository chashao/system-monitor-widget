import { describe, expect, it } from "vitest";
import { formatBytes, formatMs, formatRate, pct } from "./format";

// Same cases as crates/core/src/units.rs so the two implementations agree.
describe("formatRate", () => {
  it("formats bits", () => {
    expect(formatRate(0)).toBe("0 b/s");
    expect(formatRate(100)).toBe("800 b/s");
    expect(formatRate(6_025_000)).toBe("48.2 Mb/s");
    expect(formatRate(125_000_000)).toBe("1.00 Gb/s");
  });
  it("formats bytes", () => {
    expect(formatRate(512, "bytes")).toBe("512 B/s");
    expect(formatRate(1_500, "bytes")).toBe("1.50 KB/s");
    expect(formatRate(999_600, "bytes")).toBe("1.00 MB/s");
  });
});

describe("formatBytes", () => {
  it("uses binary units", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(13_958_643_712)).toBe("13.0 GB");
    expect(formatBytes(1_000_000_000_000)).toBe("931 GB");
  });
});

describe("misc", () => {
  it("pct and ms", () => {
    expect(pct(1, 4)).toBe(25);
    expect(pct(1, 0)).toBe(0);
    expect(formatMs(null)).toBe("— ms");
    expect(formatMs(0.4)).toBe("<1 ms");
    expect(formatMs(14.2)).toBe("14 ms");
  });
});
