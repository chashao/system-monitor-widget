import { describe, expect, it } from "vitest";
import { latencyBand, ramBand, DEFAULT_LATENCY, DEFAULT_RAM } from "./bands";
import { DEFAULT_SETTINGS, validate } from "./settings";

describe("bands (twin of core/src/bands.rs)", () => {
  it("matches the Rust RAM rules", () => {
    expect(ramBand(74.9, 50, DEFAULT_RAM)).toBe("green");
    expect(ramBand(75, null, DEFAULT_RAM)).toBe("amber");
    expect(ramBand(90, null, DEFAULT_RAM)).toBe("amber");
    expect(ramBand(90.1, null, DEFAULT_RAM)).toBe("red");
    expect(ramBand(40, 95, DEFAULT_RAM)).toBe("red");
  });

  it("matches the Rust latency rules", () => {
    expect(latencyBand(39.9, 0, DEFAULT_LATENCY)).toBe("green");
    expect(latencyBand(40, 0, DEFAULT_LATENCY)).toBe("amber");
    expect(latencyBand(120, 2, DEFAULT_LATENCY)).toBe("amber");
    expect(latencyBand(121, 0, DEFAULT_LATENCY)).toBe("red");
    expect(latencyBand(10, 2.1, DEFAULT_LATENCY)).toBe("red");
    expect(latencyBand(null, 0, DEFAULT_LATENCY)).toBe("red");
  });
});

describe("validate", () => {
  it("accepts the defaults", () => {
    expect(validate(DEFAULT_SETTINGS)).toEqual({});
  });

  it("flags bad values by field", () => {
    const e = validate({
      ...DEFAULT_SETTINGS,
      latencyTarget: "example.com",
      latency: { amberMs: 100, redMs: 50, lossRedPct: 2 },
      ram: { amberPct: 75, redPct: 120, commitRedPct: 90 },
      opacity: 0.1,
    });
    expect(Object.keys(e).sort()).toEqual(["latency", "latencyTarget", "opacity", "ram"]);
    expect(validate({ ...DEFAULT_SETTINGS, latencyTarget: "256.1.1.1" }).latencyTarget).toBeDefined();
    expect(validate({ ...DEFAULT_SETTINGS, latencyTarget: " 8.8.8.8 " })).toEqual({});
  });
});
