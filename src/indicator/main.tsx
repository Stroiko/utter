import React from "react";
import ReactDOM from "react-dom/client";
import { Indicator } from "./Indicator";
import "../styles.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Indicator />
  </React.StrictMode>,
);
