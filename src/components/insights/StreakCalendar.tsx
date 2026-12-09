import type { Usage } from "../../lib/api";

const DAY_MS = 86_400_000;
const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/** A local day number as a date (read with the UTC getters). */
const dateOf = (day: number) => new Date(day * DAY_MS);

/** 0 = no words; 1–4 by quartile of the active days. */
function levels(calendar: number[]): number[] {
  const active = calendar.filter((w) => w > 0).sort((a, b) => a - b);
  if (active.length === 0) return calendar.map(() => 0);
  const q = (p: number) => active[Math.min(active.length - 1, Math.floor(p * active.length))];
  const [q1, q2, q3] = [q(0.25), q(0.5), q(0.75)];
  return calendar.map((w) => (w === 0 ? 0 : w <= q1 ? 1 : w <= q2 ? 2 : w <= q3 ? 3 : 4));
}

export function StreakCalendar({ usage: u }: { usage: Usage }) {
  const lv = levels(u.calendar);
  const weeks = Math.ceil(u.calendar.length / 7);

  // The current streak ends today, or yesterday when today has no dictation yet.
  const last = u.calendar.length - 1;
  const streakEnd = u.calendar[last] > 0 ? last : last - 1;
  const inStreak = (i: number) => u.streak_days > 0 && i <= streakEnd && i > streakEnd - u.streak_days;

  const months: { col: number; label: string }[] = [];
  for (let w = 0; w < weeks; w++) {
    const d = dateOf(u.calendar_start + w * 7);
    const prev = w > 0 ? dateOf(u.calendar_start + (w - 1) * 7) : null;
    if (!prev || prev.getUTCMonth() !== d.getUTCMonth()) {
      months.push({ col: w, label: d.toLocaleDateString(undefined, { month: "short", timeZone: "UTC" }) });
    }
  }

  return (
    <div className="ins-cal">
      <div className="ins-cal-months" style={{ gridTemplateColumns: `repeat(${weeks}, 1fr)` }} aria-hidden="true">
        {months.map((m) => (
          <span key={m.col} style={{ gridColumn: `${m.col + 1} / span 3` }}>
            {m.label}
          </span>
        ))}
      </div>
      <div className="ins-cal-body">
        <div className="ins-cal-days" aria-hidden="true">
          {WEEKDAYS.map((d) => (
            <span key={d}>{d}</span>
          ))}
        </div>
        <div className="ins-cal-grid" style={{ gridTemplateColumns: `repeat(${weeks}, 1fr)` }} role="img" aria-label={`Dictation calendar, ${u.streak_days} day streak`}>
          {u.calendar.map((words, i) => {
            const date = dateOf(u.calendar_start + i).toLocaleDateString(undefined, {
              weekday: "short",
              month: "short",
              day: "numeric",
              timeZone: "UTC",
            });
            return (
              <span
                key={i}
                className={`ins-cell ins-l${lv[i]}${inStreak(i) ? " ins-cell-streak" : ""}`}
                title={`${date}: ${words.toLocaleString()} ${words === 1 ? "word" : "words"}`}
              />
            );
          })}
        </div>
      </div>
      <div className="ins-cal-legend">
        <span>Less</span>
        {[0, 1, 2, 3, 4].map((l) => (
          <span key={l} className={`ins-cell ins-l${l}`} />
        ))}
        <span>More</span>
        <span className="ins-cal-streak-key">
          <span className="ins-cell ins-cell-streak" /> Current streak
        </span>
      </div>
    </div>
  );
}
