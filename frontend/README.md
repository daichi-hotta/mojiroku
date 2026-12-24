# mojiroku desktop UI

The Tauri app uses Vite, React, TypeScript and Tailwind CSS. See
[ADR-0006](../docs/decisions/ADR-0006_フロントはViteでNextは不採用.md) for the choice of Vite.

The UI calls Rust commands with Tauri's `invoke` and subscribes to progress events.
It needs no local HTTP server.

## Where to look

- `src/App.tsx` owns navigation and recording state across screens.
- `src/features/` groups screens and their components. Start with `home/` for recording
  options, `meeting/` for the screen of a running recording (online meeting or microphone
  only), and `detail/` for playback, transcript edits and minutes.
- `src/components/` contains shared controls.
- `src/lib/` contains typed Tauri calls, event hooks, shared types and utilities.
- `src/i18n/` contains the English and Japanese dictionaries.
- `src/index.css` defines the Tailwind theme and global styles.
- `e2e/` contains the Playwright feature map and a fake backend for browser tests.

## Run checks

From the repository root, run `npm --prefix frontend ci`, then
`npm --prefix frontend test` and `npm --prefix frontend run build`.
See the [project README](../README.md) to run the desktop app.
