// The listening pill's numbers and maths: how a mic level becomes nine bar heights. No React and
// no DOM here, so it can be tested on its own (pnpm test:meter).

export const BARS = 9;
/** How far each bar can rise: tallest in the middle. */
export const WEIGHTS = [0.42, 0.6, 0.78, 0.92, 1, 0.92, 0.78, 0.6, 0.42];
/** A bar at rest is a dot this tall; the middle bar at full loudness is MAX_PX. */
export const DOT_PX = 3;
export const MAX_PX = 20;
/** Each step out from the middle shows the loudness this much later. */
export const RIPPLE_MS = 25;

const MID = (BARS - 1) / 2;
/** Bars start moving just above room noise and are full at a raised voice. */
const FLOOR_DBFS = -50;
const FULL_DBFS = -10;
/** Above 1 so loud speech stands out from normal speech. */
const CURVE = 1.25;
const RISE_MS = 22;
const FALL_MS = 190;
/** How long the trail remembers; the outermost bars look back 4 × RIPPLE_MS. */
const TRAIL_MS = 400;
const WAVE_HEIGHT = 0.34;
const WAVE_PERIOD_MS = 1150;

/** The app's 0..1 mic level (-60..0 dBFS) as how full the bars should be, 0..1. */
export function fill(level: number): number {
  if (!Number.isFinite(level)) return 0;
  const dbfs = level * 60 - 60;
  const t = Math.min(1, Math.max(0, (dbfs - FLOOR_DBFS) / (FULL_DBFS - FLOOR_DBFS)));
  return t ** CURVE;
}

/** Moves `current` toward `goal` over `dtMs`: quickly when rising, slowly when falling. */
export function ease(current: number, goal: number, dtMs: number): number {
  const tau = goal > current ? RISE_MS : FALL_MS;
  return current + (goal - current) * (1 - Math.exp(-dtMs / tau));
}

/** The middle bar's recent values, so the outer bars can show it a moment later. */
export class Trail {
  private times: number[] = [];
  private values: number[] = [];

  push(t: number, v: number): void {
    this.times.push(t);
    this.values.push(v);
    let old = 0;
    while (this.times[old] < t - TRAIL_MS) old++;
    if (old > 0) {
      this.times.splice(0, old);
      this.values.splice(0, old);
    }
  }

  /** The value at `t`: the latest one at or before it, else the oldest known, else 0. */
  at(t: number): number {
    for (let i = this.times.length - 1; i >= 0; i--) if (this.times[i] <= t) return this.values[i];
    return this.values.length > 0 ? this.values[0] : 0;
  }

  clear(): void {
    this.times = [];
    this.values = [];
  }
}

/** The "working" wave at `tMs`: a low bump crossing the bars left to right, 0..WAVE_HEIGHT. */
export function wave(bar: number, tMs: number): number {
  // The bump starts and ends off the edges so it enters and leaves smoothly.
  const centre = ((tMs / WAVE_PERIOD_MS) % 1) * (BARS + 5) - 3;
  return WAVE_HEIGHT * Math.exp(-((bar - centre) ** 2) / 2.6);
}

/**
 * Every bar's height in px at `now`. With `ripple`, bars further from the middle show the trail
 * a little earlier in time. `waveMs` is how long the pill has been "working", or null when listening.
 */
export function heights(trail: Trail, now: number, ripple: boolean, waveMs: number | null): number[] {
  const out: number[] = [];
  for (let i = 0; i < BARS; i++) {
    const v = trail.at(ripple ? now - Math.abs(i - MID) * RIPPLE_MS : now);
    let h = DOT_PX + (MAX_PX * WEIGHTS[i] - DOT_PX) * v;
    if (waveMs !== null) h = Math.max(h, DOT_PX + (MAX_PX - DOT_PX) * wave(i, waveMs));
    out.push(h);
  }
  return out;
}
