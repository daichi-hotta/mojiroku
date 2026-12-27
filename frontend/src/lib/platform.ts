import { platform } from "@tauri-apps/plugin-os";

function onWindows(): boolean {
  try {
    return platform() === "windows";
  } catch {
    // Outside the app, for example in unit tests.
    return false;
  }
}

/** Not on Windows yet: dictation, and the question about calls that are not in the calendar. */
export const isWindows = onWindows();

/** The key of a shortcut such as find: ⌘ on macOS, Ctrl on Windows. */
export const hasShortcutKey = (e: { metaKey: boolean; ctrlKey: boolean }, windows = isWindows) =>
  windows ? e.ctrlKey && !e.metaKey : e.metaKey;
