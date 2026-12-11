import { useEffect, useRef, useState } from "react";
import { onIndicatorMode, onMicLevel, type IndicatorMode } from "../lib/api";
import { BARS, DOT_PX, Trail, ease, fill, heights } from "./meter";

const BAR_INDEXES = Array.from({ length: BARS }, (_, i) => i);

/**
 * The small "listening" pill. Its bars follow the mic while recording (loudness ripples out from
 * the middle bar); a low wave crosses them while working. It fades in and out with the mode.
 */
export function Indicator() {
  const [mode, setMode] = useState<IndicatorMode>("hidden");
  const bars = useRef<(HTMLElement | null)[]>([]);
  // Changes every frame, so it lives outside React state. `goal` is where the mic says the bars
  // should be; `value` is where the middle bar is; `trail` is where it has just been.
  const meter = useRef({ goal: 0, value: 0, trail: new Trail() });

  useEffect(() => {
    const m = meter.current;
    const offMode = onIndicatorMode((next) => {
      if (next === "listening") {
        // A new dictation starts from silence, never from the last one's bars.
        m.goal = 0;
        m.value = 0;
        m.trail.clear();
        for (const bar of bars.current) if (bar) bar.style.height = `${DOT_PX}px`;
      }
      setMode(next);
    });
    const offLevel = onMicLevel((level) => {
      m.goal = fill(level);
    });
    return () => {
      offMode.then((f) => f());
      offLevel.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (mode === "hidden") return; // the bars hold still while the pill fades out
    const m = meter.current;
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const started = performance.now();
    let last = started;
    let frame = requestAnimationFrame(function draw(now: number) {
      // A long gap (the window was hidden) must not make the bars jump.
      const dt = Math.min(64, Math.max(0, now - last));
      last = now;
      m.value = ease(m.value, mode === "listening" ? m.goal : 0, dt);
      m.trail.push(now, m.value);
      const waveMs = mode === "working" && !calm ? now - started : null;
      heights(m.trail, now, !calm, waveMs).forEach((h, i) => {
        const bar = bars.current[i];
        if (bar) bar.style.height = `${h.toFixed(2)}px`;
      });
      frame = requestAnimationFrame(draw);
    });
    return () => cancelAnimationFrame(frame);
  }, [mode]);

  return (
    <div
      className={`indicator indicator-${mode}`}
      aria-label={mode === "working" ? "Working" : "Listening"}
      aria-hidden={mode === "hidden"}
    >
      {BAR_INDEXES.map((i) => (
        <i
          key={i}
          className="indicator-bar"
          ref={(el) => {
            bars.current[i] = el;
          }}
        />
      ))}
    </div>
  );
}
