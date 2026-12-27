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

/**
 * WebView2 offers "Refresh" in its menu, and a reload during a recording loses the meeting. The menus
 * for text fields and selected text do not have it. `browserAcceleratorKeys` in tauri.conf.json turns
 * off F5 and Ctrl+R.
 */
export function keepReloadOutOfTheMenu(target: Pick<Window, "addEventListener" | "getSelection">) {
  target.addEventListener("contextmenu", (event) => {
    const editable = (event.target as Element | null)?.closest("input, textarea, [contenteditable]");
    if (!editable && !target.getSelection()?.toString()) event.preventDefault();
  });
}

/** The key of a shortcut such as find: ⌘ on macOS, Ctrl on Windows. */
export const hasShortcutKey = (e: { metaKey: boolean; ctrlKey: boolean }, windows = isWindows) =>
  windows ? e.ctrlKey && !e.metaKey : e.metaKey;
