import React from "react";
import ReactDOM from "react-dom/client";
import { followTheme } from "../lib/theme";
import { CopyCard } from "./CopyCard";
import "../styles.css";

followTheme();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <CopyCard />
  </React.StrictMode>,
);
