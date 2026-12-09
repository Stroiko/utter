import React from "react";
import ReactDOM from "react-dom/client";
import { followTheme } from "../lib/theme";
import { Suggest } from "./Suggest";
import "../styles.css";

followTheme();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Suggest />
  </React.StrictMode>,
);
