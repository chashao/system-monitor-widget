// 60-second history per row and the sparkline geometry drawn from it.
// Pure functions only, so they can be unit tested without a DOM.

export const HISTORY_POINTS = 60;

/** Fixed-size ring buffer of samples; `null` marks a gap (no reading). */
export class History {
  private values: (number | null)[] = [];
  private stamps: number[] = [];

  constructor(readonly capacity: number = HISTORY_POINTS) {}

  push(value: number | null, ts: number): void {
    this.values.push(value);
    this.stamps.push(ts);
    if (this.values.length > this.capacity) {
      this.values.shift();
      this.stamps.shift();
    }
  }

  get length(): number {
    return this.values.length;
  }

  toArray(): (number | null)[] {
    return [...this.values];
  }

  at(i: number): { value: number | null; ts: number } | undefined {
    if (i < 0 || i >= this.values.length) return undefined;
    return { value: this.values[i], ts: this.stamps[i] };
  }

  /** Largest non-null value, or 0. */
  max(): number {
    let m = 0;
    for (const v of this.values) if (v !== null && v > m) m = v;
    return m;
  }
}

export interface SparkPaths {
  /** Stroke path; separate sub-paths around gaps. Empty when nothing to draw. */
  line: string;
  /** Closed area under the line, same gaps. */
  area: string;
}

const r1 = (n: number): string => (Math.round(n * 10) / 10).toString();

/**
 * Sparkline paths for `values` in a `width`×`height` box. The newest value
 * sits at the right edge and the x step assumes `capacity` points, so a
 * history that is still filling grows in from the right. Values are scaled to
 * `max` (clamped to [0, max]); `max <= 0` draws a flat baseline.
 */
export function sparkPaths(
  values: (number | null)[],
  width: number,
  height: number,
  max: number,
  capacity: number = HISTORY_POINTS,
): SparkPaths {
  const step = capacity > 1 ? width / (capacity - 1) : width;
  const offset = capacity - values.length;
  const y = (v: number): number => {
    const f = max > 0 ? Math.min(Math.max(v / max, 0), 1) : 0;
    return height - f * height;
  };
  let line = "";
  let area = "";
  let run: [number, number][] = [];
  const flush = (): void => {
    if (run.length === 0) return;
    const pts = run.length === 1 ? [run[0], [run[0][0] + 0.01, run[0][1]] as [number, number]] : run;
    line += pts.map(([px, py], i) => `${i ? "L" : "M"}${r1(px)} ${r1(py)}`).join("");
    area +=
      `M${r1(pts[0][0])} ${r1(height)}` +
      pts.map(([px, py]) => `L${r1(px)} ${r1(py)}`).join("") +
      `L${r1(pts[pts.length - 1][0])} ${r1(height)}Z`;
    run = [];
  };
  values.forEach((v, i) => {
    if (v === null) {
      flush();
      return;
    }
    run.push([(offset + i) * step, y(v)]);
  });
  flush();
  return { line, area };
}

/** Index into a history of `length` points for a pointer at `x` in a box of `width`. */
export function sparkIndexAt(
  x: number,
  width: number,
  length: number,
  capacity: number = HISTORY_POINTS,
): number | null {
  if (length === 0 || width <= 0) return null;
  const step = capacity > 1 ? width / (capacity - 1) : width;
  const slot = Math.round(x / step);
  const i = slot - (capacity - length);
  if (i < 0) return null;
  return Math.min(i, length - 1);
}

/** Auto-scale ceiling: at least `floor`, else the next "nice" number above `peak`. */
export function niceMax(peak: number, floor: number): number {
  const target = Math.max(peak, floor);
  if (target <= 0) return floor;
  const mag = 10 ** Math.floor(Math.log10(target));
  for (const m of [1, 2, 2.5, 5, 10]) {
    if (m * mag >= target) return m * mag;
  }
  return 10 * mag;
}
