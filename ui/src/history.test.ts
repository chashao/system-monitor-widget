import { describe, expect, it } from "vitest";
import { History, niceMax, sparkIndexAt, sparkPaths } from "./history";

describe("History", () => {
  it("keeps only the newest points", () => {
    const h = new History(3);
    [1, 2, 3, 4].forEach((v, i) => h.push(v, i));
    expect(h.toArray()).toEqual([2, 3, 4]);
    expect(h.at(0)).toEqual({ value: 2, ts: 1 });
    expect(h.at(3)).toBeUndefined();
  });

  it("ignores gaps when finding the peak", () => {
    const h = new History(5);
    h.push(null, 0);
    h.push(7, 1);
    h.push(3, 2);
    expect(h.max()).toBe(7);
    expect(new History().max()).toBe(0);
  });
});

describe("sparkPaths", () => {
  it("anchors the newest value at the right edge", () => {
    const p = sparkPaths([0, 50, 100], 100, 10, 100, 3);
    expect(p.line).toBe("M0 10L50 5L100 0");
    expect(p.area).toBe("M0 10L0 10L50 5L100 0L100 10Z");
  });

  it("grows in from the right while the history fills", () => {
    const p = sparkPaths([100], 100, 10, 100, 3);
    expect(p.line.startsWith("M100 0")).toBe(true);
  });

  it("breaks the line at gaps and clamps out-of-range values", () => {
    const p = sparkPaths([10, null, 200, -5], 30, 10, 100, 4);
    expect(p.line).toBe("M0 9L0 9" + "M20 0L30 10");
    expect(p.area.match(/Z/g)).toHaveLength(2);
  });

  it("draws nothing for an empty or all-gap history", () => {
    expect(sparkPaths([], 120, 30, 100)).toEqual({ line: "", area: "" });
    expect(sparkPaths([null, null], 120, 30, 100)).toEqual({ line: "", area: "" });
  });
});

describe("sparkIndexAt", () => {
  it("maps a pointer to the nearest recorded point", () => {
    expect(sparkIndexAt(100, 100, 3, 3)).toBe(2);
    expect(sparkIndexAt(0, 100, 3, 3)).toBe(0);
    expect(sparkIndexAt(48, 100, 3, 3)).toBe(1);
  });

  it("returns null left of a history that is still filling", () => {
    expect(sparkIndexAt(0, 100, 2, 5)).toBeNull();
    expect(sparkIndexAt(100, 100, 2, 5)).toBe(1);
    expect(sparkIndexAt(50, 100, 0)).toBeNull();
  });
});

describe("niceMax", () => {
  it("rounds up to a nice ceiling with a floor", () => {
    expect(niceMax(0, 50)).toBe(50);
    expect(niceMax(37, 50)).toBe(50);
    expect(niceMax(130, 50)).toBe(200);
    expect(niceMax(2_100_000, 125_000)).toBe(2_500_000);
    expect(niceMax(600, 50)).toBe(1000);
  });
});
