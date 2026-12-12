import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { installTooltips, removeContextMenu } from "./lib/tooltips";
import "./styles.css";

installTooltips();
removeContextMenu();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
