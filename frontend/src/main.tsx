import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { AccessWindow } from "./features/dictation/guide/AccessWindow";
// Bundle DM Mono locally for numbers and timestamps.
import "@fontsource/dm-mono/400.css";
import "@fontsource/dm-mono/500.css";
import "./index.css";
import { isWindows, keepReloadOutOfTheMenu } from "./lib/platform";

if (isWindows) keepReloadOutOfTheMenu(window);

function render() {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      {/* Rust opens the second window with this address (dictation/guide.rs). */}
      {location.hash === "#access-guide" ? <AccessWindow /> : <App />}
    </React.StrictMode>,
  );
}

// Browser E2E build mode.
if (import.meta.env.MODE === "e2e") {
  void import("../e2e/fake-backend").then(({ installFakeBackend }) => {
    installFakeBackend();
    render();
  });
} else {
  render();
}
