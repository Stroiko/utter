// Unit tests for the listening pill's maths. Run: pnpm test:meter
// (Node's own test runner; it reads the .ts file directly, so there is nothing to install.)
import assert from "node:assert/strict";
import { test } from "node:test";
import { BARS, DOT_PX, MAX_PX, RIPPLE_MS, Trail, WEIGHTS, ease, fill, heights, wave } from "../../src/indicator/meter.ts";

/** The 0..1 level the app sends for a loudness in dBFS. */
const level = (dbfs) => (dbfs + 60) / 60;
const near = (a, b, eps = 1e-6) => assert.ok(Math.abs(a - b) < eps, `${a} is not ${b}`);

test("bars stay still for room noise and fill at a raised voice", () => {
  assert.equal(fill(0), 0);
  assert.equal(fill(level(-50)), 0);
  near(fill(level(-10)), 1);
  assert.equal(fill(1), 1);
  near(fill(level(-30)), 0.5 ** 1.25);
});

test("soft, normal and loud speech are clearly apart", () => {
  const [soft, normal, loud] = [-40, -27, -14].map((db) => fill(level(db)));
  assert.ok(normal - soft > 0.25, `soft ${soft} vs normal ${normal}`);
  assert.ok(loud - normal > 0.25, `normal ${normal} vs loud ${loud}`);
});

test("a reading that is not a number shows as silence", () => {
  assert.equal(fill(NaN), 0);
  assert.equal(fill(Infinity), 0);
  assert.equal(fill(undefined), 0);
});

test("bars rise fast and fall slowly, without overshooting", () => {
  assert.ok(ease(0, 1, 30) > 0.7, "most of the way up within two level readings");
  assert.ok(ease(1, 0, 30) > 0.8, "barely fallen after 30 ms");
  assert.ok(ease(1, 0, 600) < 0.05, "down after 0.6 s");
  assert.ok(ease(0, 1, 60_000) <= 1);
  assert.equal(ease(0.4, 1, 0), 0.4);
});

test("the trail gives the value as it was at an earlier moment", () => {
  const trail = new Trail();
  assert.equal(trail.at(100), 0, "empty");
  trail.push(0, 0.1);
  trail.push(10, 0.5);
  trail.push(20, 0.9);
  assert.equal(trail.at(20), 0.9);
  assert.equal(trail.at(25), 0.9);
  assert.equal(trail.at(15), 0.5);
  assert.equal(trail.at(-5), 0.1, "before it began: the oldest it knows");
  trail.push(1000, 0.3);
  assert.equal(trail.at(15), 0.3, "old moments are forgotten");
  trail.clear();
  assert.equal(trail.at(1000), 0);
});

test("silence is a row of dots; full loudness is tallest in the middle", () => {
  const trail = new Trail();
  trail.push(0, 0);
  assert.deepEqual(heights(trail, 0, true, null), Array(BARS).fill(DOT_PX));

  trail.clear();
  trail.push(0, 1);
  const full = heights(trail, 300, true, null);
  assert.equal(full.length, BARS);
  near(full[4], MAX_PX);
  near(full[0], MAX_PX * WEIGHTS[0]);
  assert.deepEqual(full, [...full].reverse(), "symmetric");
  for (let i = 0; i < 4; i++) assert.ok(full[i] < full[i + 1], "rises to the middle");
});

test("loudness ripples out from the middle", () => {
  const trail = new Trail();
  trail.push(800, 0);
  trail.push(1000, 1); // a sudden loud sound, after silence
  const justAfter = heights(trail, 1000 + RIPPLE_MS * 1.5, true, null);
  near(justAfter[4], MAX_PX); // the centre has it
  assert.ok(justAfter[3] > DOT_PX && justAfter[5] > DOT_PX, "one step out has it");
  assert.equal(justAfter[2], DOT_PX, "two steps out not yet");
  assert.equal(justAfter[0], DOT_PX);
  assert.equal(justAfter[8], DOT_PX);

  const noRipple = heights(trail, 1000 + RIPPLE_MS * 1.5, false, null);
  assert.ok(noRipple.every((h) => h > DOT_PX), "without ripple every bar moves at once");
});

test("the working wave is a low bump that crosses left to right and repeats", () => {
  const peakBar = (t) => {
    const w = Array.from({ length: BARS }, (_, i) => wave(i, t));
    return w.indexOf(Math.max(...w));
  };
  for (let t = 0; t < 2300; t += 50) for (let i = 0; i < BARS; i++) assert.ok(wave(i, t) >= 0 && wave(i, t) <= 0.34 + 1e-9);
  assert.ok(peakBar(400) < peakBar(600) && peakBar(600) < peakBar(800), "moves right");
  near(wave(3, 500), wave(3, 500 + 1150));

  const trail = new Trail();
  trail.push(0, 0);
  const working = heights(trail, 0, true, 600);
  assert.ok(Math.max(...working) > DOT_PX + 2, "the wave lifts some bars");
  assert.ok(Math.max(...working) < MAX_PX / 2, "but stays low");
});
