import { useEffect, useRef, useState } from "react";
import { onIndicatorMode, onMicLevel, type IndicatorMode } from "../lib/api";

/** How much each bar follows the level: the middle bars move most, like a voice meter. */
const BAR_WEIGHTS = [0.45, 0.75, 1, 0.75, 0.45];

/** The small "listening" pill. Bars follow the mic while recording; dots pulse while working. */
export function Indicator() {
  const [mode, setMode] = useState<IndicatorMode>("listening");
  const [level, setLevel] = useState(0);
  const smooth = useRef(0);

  useEffect(() => {
    const offMode = onIndicatorMode((m) => {
      setMode(m);
      if (m === "listening") {
        smooth.current = 0;
        setLevel(0);
      }
    });
    const offLevel = onMicLevel((v) => {
      // Rise fast, fall slowly, so the bars read as a voice and not as flicker.
      smooth.current = v > smooth.current ? v : smooth.current * 0.8 + v * 0.2;
      setLevel(smooth.current);
    });
    return () => {
      offMode.then((f) => f());
      offLevel.then((f) => f());
    };
  }, []);

  // Quiet room noise sits near 0.2; speech around 0.5–0.8. Stretch that range.
  const voice = Math.min(1, Math.max(0, (level - 0.2) / 0.6));

  return (
    <div className={`indicator indicator-${mode}`} aria-label={mode === "listening" ? "Listening" : "Working"}>
      {mode === "listening"
        ? BAR_WEIGHTS.map((w, i) => (
            <i key={i} className="indicator-bar" style={{ transform: `scaleY(${0.18 + 0.82 * voice * w})` }} />
          ))
        : [0, 1, 2].map((i) => <i key={i} className="indicator-dot" style={{ animationDelay: `${i * 0.15}s` }} />)}
    </div>
  );
}
