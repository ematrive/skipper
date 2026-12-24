import React, { lazy, Suspense } from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { PANEL_LABEL } from "./lib/menubarPanel";
import "./index.css";
import "./lib/theme";
import "./lib/inputs";
import "./lib/rightclick";
import "./lib/settings";
import "./lib/links";
import "./lib/diaglog";

/** The panel of a menu bar widget has its own small root, not the whole app. */
const isPanel = (() => {
  try {
    return getCurrentWindow().label === PANEL_LABEL;
  } catch {
    return false;
  }
})();
// The document of a window never scrolls (index.css); the panel's does, when it is taller than the screen.
if (!isPanel) document.documentElement.classList.add("app-window");
const Root = isPanel ? lazy(() => import("./features/menubar/PanelRoot").then((m) => ({ default: m.PanelRoot }))) : lazy(() => import("./App"));

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Suspense fallback={null}>
      <Root />
    </Suspense>
  </React.StrictMode>,
);
