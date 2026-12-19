import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { installNoAutofill } from "./lib/inputs";
import { installTooltips, removeContextMenu } from "./lib/tooltips";
import "./lib/platform";
import "./styles.css";

installTooltips();
installNoAutofill();
removeContextMenu();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
