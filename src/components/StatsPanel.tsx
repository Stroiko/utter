import type { Stats } from "../lib/api";

const fmt = new Intl.NumberFormat();

export function StatsPanel({ stats }: { stats: Stats | null }) {
  return (
    <aside className="stats" aria-label="Your stats">
      <div className="stat">
        <span className="stat-value">{stats ? fmt.format(stats.total_words) : "–"}</span>
        <span className="stat-label">Total words</span>
      </div>
      <div className="stat">
        <span className="stat-value">{stats?.wpm != null ? stats.wpm : "–"}</span>
        <span className="stat-label">Words per minute</span>
        {stats && stats.wpm == null && <span className="stat-note">after a minute of dictation</span>}
      </div>
      <div className="stat">
        <span className="stat-value">{stats ? stats.streak_days : "–"}</span>
        <span className="stat-label">Day streak</span>
      </div>
      <p className="powered">Powered by Parakeet</p>
    </aside>
  );
}
