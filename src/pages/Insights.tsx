import { useEffect, useState } from "react";
import { insights, onDictation, type Insights as Data } from "../lib/api";
import { UsageTab } from "../components/insights/UsageTab";
import { VoiceTab } from "../components/insights/VoiceTab";

type Tab = "usage" | "voice";

const TABS: { id: Tab; label: string }[] = [
  { id: "usage", label: "Your usage" },
  { id: "voice", label: "Your voice" },
];

export function Insights() {
  const [tab, setTab] = useState<Tab>("usage");
  const [data, setData] = useState<Data | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const refresh = () =>
      insights
        .get()
        .then((d) => {
          setData(d);
          setError(null);
        })
        .catch((e) => setError(String(e)));
    refresh();
    const off = onDictation(() => refresh());
    return () => {
      off.then((f) => f());
    };
  }, []);

  return (
    <section className="page insights">
      <header className="page-head">
        <h1>Insights</h1>
      </header>

      <div className="ins-tabs" role="tablist" aria-label="Insights">
        {TABS.map((t) => (
          <button
            key={t.id}
            id={`ins-tab-${t.id}`}
            role="tab"
            className="ins-tab"
            aria-selected={tab === t.id}
            aria-controls={`ins-panel-${t.id}`}
            onClick={() => setTab(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}

      <div id={`ins-panel-${tab}`} role="tabpanel" aria-labelledby={`ins-tab-${tab}`}>
        {data && (tab === "usage" ? <UsageTab usage={data.usage} /> : <VoiceTab voice={data.voice} />)}
      </div>

      <p className="ins-foot">Based only on dictations stored on this PC.</p>
    </section>
  );
}
