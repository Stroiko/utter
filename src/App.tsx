import { useEffect, useState } from "react";
import "./styles.css";
import { Sidebar, type PageId } from "./components/Sidebar";
import { Dictionary } from "./pages/Dictionary";
import { Home } from "./pages/Home";
import { Insights } from "./pages/Insights";
import { Placeholder } from "./pages/Placeholder";
import { Settings } from "./pages/Settings";
import { Snippets } from "./pages/Snippets";
import { TestingDialog } from "./components/TestingDialog";
import { TitleBar } from "./components/TitleBar";
import { appErrors, onAppError, type AppError, type HistoryEntry } from "./lib/api";

const ERROR_HEADLINE: Record<AppError["kind"], string> = {
  dictation: "Dictation isn't available.",
  storage: "Your dictionary and history aren't being saved.",
};

const PLACEHOLDERS: Record<Exclude<PageId, "dictionary" | "home" | "insights" | "settings" | "snippets">, { title: string; note: string }> = {
  style: { title: "Style", note: "Casual in chat, formal in email. Coming in a later build." },
};

export default function App() {
  const [page, setPage] = useState<PageId>("home");
  const [appError, setAppError] = useState<AppError | null>(null);
  const [testing, setTesting] = useState<{ entry: HistoryEntry; update: (e: HistoryEntry) => void } | null>(null);

  useEffect(() => {
    const off = onAppError(setAppError);
    appErrors()
      .then((errors) => errors.length > 0 && setAppError(errors[errors.length - 1]))
      .catch(() => {});
    return () => {
      off.then((f) => f());
    };
  }, []);

  return (
    <div className="shell">
      <Sidebar page={page} onNavigate={setPage} />
      <main className="main">
        <TitleBar />
        <div className="main-body">
          {appError && (
            <div className="app-error" role="alert">
              <strong>{ERROR_HEADLINE[appError.kind]}</strong>
              <span className="app-error-detail">{appError.message}</span>
              <button onClick={() => setAppError(null)} aria-label="Dismiss">
                Dismiss
              </button>
            </div>
          )}
          {page === "home" ? (
            <Home onMarkForTesting={(entry, update) => setTesting({ entry, update })} />
          ) : page === "insights" ? (
            <Insights />
          ) : page === "dictionary" ? (
            <Dictionary />
          ) : page === "snippets" ? (
            <Snippets />
          ) : page === "settings" ? (
            <Settings />
          ) : (
            <Placeholder {...PLACEHOLDERS[page]} />
          )}
        </div>
      </main>
      {testing && <TestingDialog entry={testing.entry} onSaved={testing.update} onClose={() => setTesting(null)} />}
    </div>
  );
}
