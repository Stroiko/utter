/** Fast talkers reach ~200 wpm; the ring is full there. */
const FULL_WPM = 200;

export function WpmGauge({ wpm }: { wpm: number | null }) {
  const fill = Math.min((wpm ?? 0) / FULL_WPM, 1) * 100;
  const arc = "M 10 60 A 50 50 0 0 1 110 60";
  return (
    <svg className="ins-gauge" viewBox="0 0 120 66" aria-hidden="true">
      <path d={arc} pathLength={100} className="ins-gauge-track" />
      {fill > 0 && <path d={arc} pathLength={100} className="ins-gauge-fill" strokeDasharray={`${fill} 100`} />}
    </svg>
  );
}
