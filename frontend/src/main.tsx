import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
// DM Mono（数字・タイムスタンプ用）をローカル同梱（CDN 非依存＝オフラインで動く）。
import "@fontsource/dm-mono/400.css";
import "@fontsource/dm-mono/500.css";
import "./index.css";

function render() {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}

// ブラウザ E2E 用ビルド（`vite build --mode e2e`）だけ、Tauri の IPC を偽のバックエンドに差し替える
// （Issue #172）。通常のビルドでは MODE が定数で畳まれ、この分岐と e2e/ のコードは成果物に入らない。
if (import.meta.env.MODE === "e2e") {
  void import("../e2e/fake-backend").then(({ installFakeBackend }) => {
    installFakeBackend();
    render();
  });
} else {
  render();
}
