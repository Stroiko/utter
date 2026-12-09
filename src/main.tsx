import React from "react";
import ReactDOM from "react-dom/client";
import { followTheme } from "./lib/theme";
import App from "./App";

followTheme({ show: true });

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
