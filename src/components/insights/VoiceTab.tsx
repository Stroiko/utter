import type { Voice } from "../../lib/api";

const NOT_YET = "Dictate a few more times to see this.";

function Quote({ text, label, empty }: { text: string | null; label: string; empty: string }) {
  return (
    <article className="ins-card ins-quote">
      {text ? <q className="ins-quote-text">{text}</q> : <p className="ins-empty">{empty}</p>}
      <span className="ins-label">{label}</span>
    </article>
  );
}

export function VoiceTab({ voice: v }: { voice: Voice }) {
  return (
    <div className="ins-voice">
      <article className="ins-card ins-profile">
        {v.profile ? (
          <>
            <h2 className="ins-serif">{v.profile.name}</h2>
            <span className="ins-label">Voice profile</span>
            <p className="ins-line">{v.profile.summary}</p>
          </>
        ) : (
          <>
            <span className="ins-label">Voice profile</span>
            <p className="ins-empty">Your profile appears after about 10 dictations.</p>
          </>
        )}
      </article>

      <div className="ins-row ins-row-voice">
        <div className="ins-stack">
          <Quote text={v.catchphrase} label="Catchphrase" empty="No phrase you repeat often yet." />
          <Quote text={v.top_word} label="Most used word" empty={NOT_YET} />
          <Quote text={v.top_corrected} label="Most corrected word" empty="Fix a word in a dictation to see this." />
        </div>

        <article className="ins-card ins-peak">
          <svg className="ins-peak-icon" viewBox="0 0 24 24" aria-hidden="true">
            <circle cx="12" cy="12" r="9" />
            <path d="M12 7v5l3 2" />
          </svg>
          {v.peak ? (
            <>
              <h2 className="ins-serif">{v.peak.title}</h2>
              <span className="ins-label">Your peak time &amp; place</span>
              <p className="ins-line">{v.peak.summary}</p>
            </>
          ) : (
            <>
              <span className="ins-label">Your peak time &amp; place</span>
              <p className="ins-empty">{NOT_YET}</p>
            </>
          )}
        </article>
      </div>
    </div>
  );
}
