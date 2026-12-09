import type { Usage } from "../../lib/api";
import { StreakCalendar } from "./StreakCalendar";
import { WpmGauge } from "./WpmGauge";

const fmt = new Intl.NumberFormat();

function novelsLine(novels: number, words: number): string {
  if (words === 0) return "Your first words will show up here.";
  if (novels >= 1) return `That's about ${novels} ${novels === 1 ? "novel" : "novels"} worth of words.`;
  const pct = Math.max(1, Math.round(novels * 100));
  return `That's ${pct}% of a novel. Keep talking.`;
}

export function UsageTab({ usage: u }: { usage: Usage }) {
  return (
    <div className="ins-usage">
      <div className="ins-row ins-row-top">
        <article className="ins-card">
          <span className="ins-big">{u.wpm ?? "–"}</span>
          <span className="ins-label">Words per minute</span>
          <WpmGauge wpm={u.wpm} />
          <p className="ins-note">
            {u.times_faster != null
              ? `${u.times_faster}× faster than typing (40 wpm)`
              : "Shows up after a minute of dictation."}
          </p>
        </article>

        <article className="ins-card">
          <span className="ins-big">{fmt.format(u.words_corrected + u.dictionary_words)}</span>
          <span className="ins-label">Fixes</span>
          <dl className="ins-fixes">
            <div>
              <dt>Words corrected</dt>
              <dd>{fmt.format(u.words_corrected)}</dd>
            </div>
            <div>
              <dt>Dictionary words</dt>
              <dd>{fmt.format(u.dictionary_words)}</dd>
            </div>
          </dl>
        </article>

        <article className="ins-card ins-card-wide">
          <div className="ins-card-head">
            <span className="ins-big">{fmt.format(u.total_words)}</span>
            {u.change_pct != null && (
              <span className={`ins-chip ${u.change_pct < 0 ? "ins-chip-down" : ""}`} title="Last 30 days vs the 30 before">
                {u.change_pct >= 0 ? "↗" : "↘"} {Math.abs(u.change_pct)}% this month
              </span>
            )}
          </div>
          <span className="ins-label">Total words dictated</span>
          <p className="ins-line">{novelsLine(u.novels, u.total_words)}</p>
          <p className="ins-note">
            {fmt.format(u.dictations)} {u.dictations === 1 ? "dictation" : "dictations"} · {fmt.format(u.words_30d)} words in
            the last 30 days
          </p>
        </article>
      </div>

      <div className="ins-row ins-row-bottom">
        <article className="ins-card">
          <div className="ins-card-head">
            <h2 className="ins-title">Where you dictate</h2>
            <span className="ins-meta">Apps used | {u.apps_used}</span>
          </div>
          {u.apps.length === 0 ? (
            <p className="ins-empty">Dictate into a few apps to see this.</p>
          ) : (
            <ul className="ins-apps">
              {u.apps.map((a) => (
                <li key={a.label}>
                  <span className="ins-app-bar" style={{ ["--pct" as string]: `${Math.max(a.pct, 6)}%` }}>
                    {a.pct}%
                  </span>
                  <span className="ins-app-text">
                    <span className="ins-app-name">{a.label}</span>
                    <span className="ins-app-words">{fmt.format(a.words)} words</span>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </article>

        <article className="ins-card">
          <div className="ins-card-head">
            <h2 className="ins-title">
              {u.streak_days} day streak
            </h2>
            <span className="ins-meta">Longest streak | {u.longest_streak} {u.longest_streak === 1 ? "day" : "days"}</span>
          </div>
          <StreakCalendar usage={u} />
        </article>
      </div>
    </div>
  );
}
