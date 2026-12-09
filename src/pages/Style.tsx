import { useEffect, useState } from "react";
import { style as api, type StyleCategory, type Styles, type Tone } from "../lib/api";

const CATEGORIES: { id: StyleCategory; label: string; where: string; apps: string[]; sample: string }[] = [
  {
    id: "personal",
    label: "Personal messages",
    where: "Used when you dictate into chats with friends and family.",
    apps: ["WhatsApp", "Discord", "Telegram", "Signal", "Messenger", "Phone Link"],
    sample: "Hey, are you free for lunch tomorrow? Let's do 12 if that works for you.",
  },
  {
    id: "work",
    label: "Work messages",
    where: "Used when you dictate into team chat.",
    apps: ["Slack", "Microsoft Teams", "Zoom", "Google Chat", "Mattermost", "Webex"],
    sample: "Quick update on the launch. The build is green and I'll ship it after lunch.",
  },
  {
    id: "email",
    label: "Email",
    where: "Used when you dictate into email.",
    apps: ["Outlook", "Gmail", "Thunderbird", "Proton Mail", "Yahoo Mail", "Superhuman"],
    sample: "Hi Sam, thanks for sending this over. I'll review it today and get back to you by Friday.",
  },
  {
    id: "other",
    label: "Other",
    where: "Used everywhere else: documents, notes, browsers, code editors.",
    apps: [],
    sample: "Pick up groceries on the way home and call the dentist before five.",
  },
];

const TONES: { id: Tone; name: string; rule: string; personalOnly?: boolean }[] = [
  { id: "formal", name: "Formal.", rule: "Capitals and full punctuation" },
  { id: "casual", name: "Casual", rule: "Capitals, no full stop at the end" },
  { id: "very_casual", name: "very casual", rule: "No capitals, no full stop at the end", personalOnly: true },
  { id: "excited", name: "Excited!", rule: "Ends on an exclamation mark" },
];

/** Shows a tone on a sample. Mirrors style::apply in the Rust backend for plain sentences. */
function preview(text: string, tone: Tone): string {
  const endsOnStop = text.endsWith(".") && !text.endsWith("..");
  switch (tone) {
    case "formal":
      return text;
    case "casual":
      return endsOnStop ? text.slice(0, -1) : text;
    case "very_casual":
      return (endsOnStop ? text.slice(0, -1) : text).replace(/\b([A-Z])([a-z']*)\b/g, (_, a: string, b: string) => a.toLowerCase() + b);
    case "excited":
      return endsOnStop ? `${text.slice(0, -1)}!` : text;
  }
}

export function Style() {
  const [tab, setTab] = useState<StyleCategory>("personal");
  const [styles, setStyles] = useState<Styles | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.get().then(setStyles).catch((e) => setError(String(e)));
  }, []);

  async function choose(tone: Tone) {
    try {
      setStyles(await api.set(tab, tone));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  const category = CATEGORIES.find((c) => c.id === tab)!;
  const tones = TONES.filter((t) => !t.personalOnly || tab === "personal");

  return (
    <section className="page style-page">
      <header className="page-head">
        <h1>Style</h1>
        <p className="lead">
          Pick how your words look in each kind of app. Utter only changes capitals and end punctuation, never what you
          said.
        </p>
      </header>

      <div className="ins-tabs" role="tablist" aria-label="Kind of app">
        {CATEGORIES.map((c) => (
          <button
            key={c.id}
            id={`style-tab-${c.id}`}
            role="tab"
            className="ins-tab"
            aria-selected={tab === c.id}
            aria-controls="style-panel"
            onClick={() => setTab(c.id)}
          >
            {c.label}
          </button>
        ))}
      </div>

      <div id="style-panel" role="tabpanel" aria-labelledby={`style-tab-${tab}`}>
        <div className="style-where">
          <p>{category.where}</p>
          {category.apps.length > 0 && (
            <ul className="style-apps" aria-label="Apps">
              {category.apps.map((a) => (
                <li key={a}>{a}</li>
              ))}
            </ul>
          )}
        </div>

        <div className="style-grid" role="radiogroup" aria-label={`Style for ${category.label.toLowerCase()}`}>
          {tones.map((t) => (
            <button
              key={t.id}
              type="button"
              role="radio"
              aria-checked={styles?.[tab] === t.id}
              disabled={!styles}
              className="style-card"
              onClick={() => choose(t.id)}
            >
              <span className="style-name">{t.name}</span>
              <span className="style-rule">{t.rule}</span>
              <span className="style-bubble">{preview(category.sample, t.id)}</span>
            </button>
          ))}
        </div>
      </div>

      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}

      <p className="ins-foot">
        Applies from your next dictation. In a browser, Utter reads the tab title to tell Gmail from Slack.
      </p>
    </section>
  );
}
