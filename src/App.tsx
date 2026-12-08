import { useEffect, useState } from "react";
import "./styles.css";
import { Sidebar, type PageId } from "./components/Sidebar";
import { Dictionary } from "./pages/Dictionary";
import { Placeholder } from "./pages/Placeholder";
import { appErrors, onAppError, type AppError } from "./lib/api";

const ERROR_HEADLINE: Record<AppError["kind"], string> = {
  dictation: "Dictation isn't available.",
  storage: "Your dictionary isn't being saved.",
};

const PLACEHOLDERS: Record<Exclude<PageId, "dictionary">, { title: string; note: string }> = {
  home: { title: "Home", note: "Today's dictations and your stats will live here. Hold Ctrl + Win to dictate." },
  snippets: { title: "Snippets", note: "Say a short phrase, get saved text. Coming in a later build." },
  style: { title: "Style", note: "Casual in chat, formal in email. Coming in a later build." },
  settings: { title: "Settings", note: "Hotkeys, microphone and start with Windows. Coming in a later build." },
};

export default function App() {
  const [page, setPage] = useState<PageId>("dictionary");
  const [appError, setAppError] = useState<AppError | null>(null);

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
        {appError && (
          <div className="app-error" role="alert">
            <strong>{ERROR_HEADLINE[appError.kind]}</strong>
            <span className="app-error-detail">{appError.message}</span>
            <button onClick={() => setAppError(null)} aria-label="Dismiss">
              Dismiss
            </button>
          </div>
        )}
        {page === "dictionary" ? <Dictionary /> : <Placeholder {...PLACEHOLDERS[page]} />}
      </main>
    </div>
  );
}
