import { useEffect, useRef, useState } from "react";
import { copyCards, onCopyCard, type CopyCardData } from "../lib/api";

/** Hidden after this long unless the mouse is on it. */
const SHOW_FOR_MS = 12_000;
/** After the mouse leaves. */
const AFTER_LEAVE_MS = 4_000;
/** After Copy, long enough to read "Copied". */
const AFTER_COPY_MS = 1_000;

const COPY: Record<CopyCardData["reason"], { title: string; detail: string }> = {
  no_text_field: { title: "No text box to paste into", detail: "Copy it, then paste where you need it." },
  on_clipboard: { title: "Couldn't paste", detail: "It's on your clipboard. Press Ctrl+V to paste it." },
};

/** Shows a dictation that couldn't be pasted, with a Copy button. */
export function CopyCard() {
  const [card, setCard] = useState<CopyCardData | null>(null);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const timer = useRef<number | undefined>(undefined);

  function close(c: CopyCardData) {
    window.clearTimeout(timer.current);
    copyCards.close(c.id).catch(() => {});
    setCard((cur) => (cur?.id === c.id ? null : cur));
  }

  function closeIn(c: CopyCardData, ms: number) {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => close(c), ms);
  }

  useEffect(() => {
    const open = (c: CopyCardData) => {
      setCard(c);
      setCopied(false);
      setError(null);
      closeIn(c, SHOW_FOR_MS);
    };
    copyCards.current().then((c) => c && open(c)).catch(() => {});
    const off = onCopyCard(open);
    return () => {
      window.clearTimeout(timer.current);
      off.then((f) => f());
    };
  }, []);

  if (!card) return null;
  const words = COPY[card.reason];

  async function copy() {
    if (!card) return;
    try {
      await copyCards.copy(card.id);
      setCopied(true);
      setError(null);
      closeIn(card, AFTER_COPY_MS);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div
      className="copycard"
      role="dialog"
      aria-label={words.title}
      onMouseEnter={() => window.clearTimeout(timer.current)}
      onMouseLeave={() => !copied && closeIn(card, AFTER_LEAVE_MS)}
    >
      <div className="copycard-head">
        <p className="copycard-title">{words.title}</p>
        <button type="button" className="copycard-close" aria-label="Close" onClick={() => close(card)}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M6 6l12 12M18 6 6 18" />
          </svg>
        </button>
      </div>
      <p className="copycard-text">{card.text}</p>
      <div className="copycard-foot">
        <span className="copycard-detail">{error ?? words.detail}</span>
        <button type="button" className="copycard-copy" onClick={copy} disabled={copied}>
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
    </div>
  );
}
