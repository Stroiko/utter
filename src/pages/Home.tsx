import { useEffect, useState } from "react";
import { history, onDictation, onDictionaryChanged, type HistoryEntry, type Stats } from "../lib/api";
import { HistoryRow } from "../components/HistoryRow";
import { StatsPanel } from "../components/StatsPanel";

function dayKey(unix: number): string {
  const d = new Date(unix * 1000);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
}

function dayLabel(unix: number): string {
  const d = new Date(unix * 1000);
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (dayKey(unix) === dayKey(today.getTime() / 1000)) return "Today";
  if (dayKey(unix) === dayKey(yesterday.getTime() / 1000)) return "Yesterday";
  return d.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
}

function groupByDay(entries: HistoryEntry[]): { key: string; label: string; entries: HistoryEntry[] }[] {
  const groups: { key: string; label: string; entries: HistoryEntry[] }[] = [];
  for (const e of entries) {
    const key = dayKey(e.created_at);
    const last = groups[groups.length - 1];
    if (last?.key === key) last.entries.push(e);
    else groups.push({ key, label: dayLabel(e.created_at), entries: [e] });
  }
  return groups;
}

interface Props {
  onMarkForTesting?: (entry: HistoryEntry, update: (e: HistoryEntry) => void) => void;
}

export function Home({ onMarkForTesting }: Props) {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [stats, setStats] = useState<Stats | null>(null);
  const [search, setSearch] = useState("");
  const [error, setError] = useState<string | null>(null);

  const refreshStats = () => history.stats().then(setStats).catch((e) => setError(String(e)));

  useEffect(() => {
    const t = setTimeout(() => {
      history
        .list(search)
        .then(setEntries)
        .catch((e) => setError(String(e)));
    }, search ? 200 : 0);
    return () => clearTimeout(t);
  }, [search]);

  useEffect(() => {
    refreshStats();
  }, []);

  useEffect(() => {
    const off = onDictation((entry) => {
      if (!search.trim()) setEntries((prev) => [entry, ...(prev ?? [])]);
      refreshStats();
    });
    return () => {
      off.then((f) => f());
    };
  }, [search]);

  // Accepting a suggestion fixes that dictation's text too.
  useEffect(() => {
    const off = onDictionaryChanged(() => {
      history
        .list(search)
        .then(setEntries)
        .catch((e) => setError(String(e)));
    });
    return () => {
      off.then((f) => f());
    };
  }, [search]);

  const update = (updated: HistoryEntry) =>
    setEntries((prev) => prev?.map((e) => (e.id === updated.id ? updated : e)) ?? null);

  const removed = (id: number) => {
    setEntries((prev) => prev?.filter((e) => e.id !== id) ?? null);
    refreshStats();
  };

  const groups = entries ? groupByDay(entries) : [];

  return (
    <section className="page home">
      <div className="home-main">
        <header className="page-head">
          <h1>Welcome back</h1>
        </header>

        <div className="search">
          <label htmlFor="history-search" className="visually-hidden">
            Search your dictations
          </label>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <circle cx="11" cy="11" r="6.5" />
            <path d="m16 16 4.5 4.5" />
          </svg>
          <input
            id="history-search"
            type="search"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search your dictations"
            autoComplete="off"
            spellCheck={false}
          />
        </div>

        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}

        {entries === null ? null : entries.length === 0 ? (
          <div className="empty">
            {search.trim() ? (
              <p>No dictations match “{search.trim()}”.</p>
            ) : (
              <p>Hold Ctrl + Win and speak. Your dictations show up here, and they stay on this PC.</p>
            )}
          </div>
        ) : (
          groups.map((g) => (
            <section key={g.key} className="day">
              <h2 className="day-label">{g.label}</h2>
              <ul className="entries">
                {g.entries.map((e) => (
                  <HistoryRow
                    key={e.id}
                    entry={e}
                    onChange={update}
                    onDeleted={removed}
                    onMarkForTesting={onMarkForTesting && ((entry) => onMarkForTesting(entry, update))}
                  />
                ))}
              </ul>
            </section>
          ))
        )}
        {entries && entries.length > 0 && (
          <p className="fix-hint">Click any word to fix it. The right spelling goes into your dictionary.</p>
        )}
      </div>
      <StatsPanel stats={stats} />
    </section>
  );
}
