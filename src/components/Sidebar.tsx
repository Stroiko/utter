import type { ReactNode } from "react";

export type PageId = "home" | "insights" | "dictionary" | "snippets" | "style" | "settings";

const NAV: { id: PageId; label: string; icon: ReactNode }[] = [
  {
    id: "home",
    label: "Home",
    icon: <path d="M3 10.5 12 3l9 7.5V21h-6v-6H9v6H3z" />,
  },
  {
    id: "insights",
    label: "Insights",
    icon: <path d="M4 20V10M10 20V4M16 20v-7M22 20H2" />,
  },
  {
    id: "dictionary",
    label: "Dictionary",
    icon: <path d="M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3zM5 17a3 3 0 0 1 3-3h11M9 8h6" />,
  },
  {
    id: "snippets",
    label: "Snippets",
    icon: <path d="M8 6 3 12l5 6M16 6l5 6-5 6M14 4l-4 16" />,
  },
  {
    id: "style",
    label: "Style",
    icon: <path d="M4 20h4L19 9a2.8 2.8 0 0 0-4-4L4 16zM13.5 6.5l4 4" />,
  },
  {
    id: "settings",
    label: "Settings",
    icon: (
      <>
        <circle cx="12" cy="12" r="3" />
        <path d="M12 2v3M12 19v3M4.2 4.2l2.1 2.1M17.7 17.7l2.1 2.1M2 12h3M19 12h3M4.2 19.8l2.1-2.1M17.7 6.3l2.1-2.1" />
      </>
    ),
  },
];

export function Sidebar({ page, onNavigate }: { page: PageId; onNavigate: (p: PageId) => void }) {
  return (
    <nav className="sidebar" aria-label="Main">
      <div className="wordmark" aria-label="Utter" data-tauri-drag-region="deep">
        <span className="wordmark-bars" aria-hidden="true">
          <i /> <i /> <i /> <i />
        </span>
        Utter
      </div>
      <ul>
        {NAV.map((item) => (
          <li key={item.id}>
            <button
              className="nav-item"
              aria-current={page === item.id ? "page" : undefined}
              onClick={() => onNavigate(item.id)}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                {item.icon}
              </svg>
              {item.label}
            </button>
          </li>
        ))}
      </ul>
      <p className="sidebar-foot">Runs on this PC. Nothing is uploaded.</p>
    </nav>
  );
}
