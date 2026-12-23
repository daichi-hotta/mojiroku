# 0015. Export PDF with top-level window.print, a Tauri permission and print styles

- Status: Accepted
- Date: 2026-06-27

## Context

Phase 6 needs a local, free PDF of the title, all summaries and transcript with correct
Japanese fonts. Browser printing and jsPDF with html2canvas both use macOS Hiragino.
Embedding Noto Sans JP in jsPDF or Rust would add over 10 MB to a roughly 12 MB DMG.
Direct saves avoid the print panel, but canvas PDFs are large images without selectable
text and require manual pagination.

On macOS 11+ wry opens the OS panel with Save as PDF through WKWebView's main-frame
`printOperationWithPrintInfo:`. Evidence includes the tauri#3066 crash trace,
wry#713 margin report and `pub fn print()` in Tauri's `webview_window.rs`. This applies
to wry 0.55.1 and Tauri 2.11.3 on macOS 26.

## Decision

Print the top-level document with `window.print()`. A hidden zero-size iframe using
`document.write` had uncertain layout and its `contentWindow.print()` never reached
native main-frame printing.

- Add `core:webview:allow-print` to `src-tauri/capabilities/default.json` and rebuild
  Rust. Tauri maps the call to `webview.print`. DevTools showed a rejected promise
  (`webview.print not allowed`) when permission was missing.
- Insert `#mojiroku-print-root` directly under body. Hide it on screen. Use
  `@media print { body > *:not(#mojiroku-print-root){display:none} }` to hide the
  app and all portals, including overlays, popovers and toasts. Reset full-height
  containers to `height:auto; overflow:visible` to avoid clipping after one page.
  Set `list-style: disc` on print lists to undo Tailwind preflight.
- In `frontend/src/lib/print.ts`, `meetingPrintBody(detail)` renders the title,
  metadata, all summaries and transcript. `meetingPrintHtml` wraps this fragment
  with doctype and styles for standalone use or later image generation.
- `mdToHtml` strips repeated heading hashes (`## # Agenda`), turns bullets into
  `<ul><li>`, pipe tables into `<table>` and bold into `<strong>`. Remove `---`
  and escape `&`, `<` and `>` so types like `Vec<String>` preserve layout ([ADR-0014](./ADR-0014_Slack送信.md)).
- `printMeetingPdf(detail)` injects the node and styles and waits two animation
  frames before printing. Prevent reentry. Clean up on `afterprint`, via a fallback
  or on synchronous failure. Temporarily set `document.title` from `exportBaseName`
  to suggest `Meeting_YYYY-MM-DD` as the filename, then restore it.
- Label the action “PDF (Print)” and explain Save as PDF in the dialog. Markdown,
  text and SRT use a direct save dialog.

## Consequences and risks

Saved a real PDF on hardware and inspected pages rendered with `gs`. Confirmed the
title, Hiragino, headings, bold, bullets, bordered Q&A table, pagination
(`break-after:avoid` for headings and `break-inside:avoid` for rows), absence of dark
UI and correct default filename. Text stays searchable and selectable with no bundled
fonts, new dependencies or Rust implementation. Retest the signed app at release.

Font subsetting would be costly. Rust `WebviewWindow::print()` remains a fallback
that can reuse the CSS. Line-based Markdown leaves links and nested lists incomplete.
Tauri has no official silent save or reliable dialog-close API (tauri#4917, open).

See [ADR-0013](./ADR-0013_Notion書き出し.md), [ADR-0014](./ADR-0014_Slack送信.md) and spec §8.
