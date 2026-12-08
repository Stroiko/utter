import React from "react";
import ReactDOM from "react-dom/client";
import { Suggest } from "./Suggest";
import "../styles.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Suggest />
  </React.StrictMode>,
);
