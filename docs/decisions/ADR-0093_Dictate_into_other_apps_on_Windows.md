# ADR-0093: Dictate into other apps on Windows

- Date: 2026-12-30
- Status: Accepted. Tried with test programs only, not yet by hand on a PC.
- Related: [ADR-0065](ADR-0065_Dictate_into_other_apps_without_a_language_model.md), [ADR-0072](ADR-0072_Keep_a_history_of_dictations_in_a_database_of_its_own.md); amends [ADR-0084](ADR-0084_Build_mojiroku_for_Windows_without_dictation_first.md)

## Context

@daichi-hotta decided that the Windows version goes to everyone only with dictation. What happens to the voice
and the text is the same code as on the Mac. The keys, the typing, the display, the password check and the
permissions are written for macOS.

## Decision

- **The same way to dictate**: hold one key, or press it twice for a long text. The first choice is the
  right Ctrl key. The right Alt key is AltGr on many keyboards, so it is only offered. A combination needs
  two of Ctrl, Alt, Shift and Win, because Ctrl or Alt with one key belong to the app in front.
- **One key alone is followed through Raw Input**, which only tells mojiroku what happened. The other keys
  are looked at just to note the time of the last press: a key within a second means a shortcut such as Ctrl+C,
  and nothing is typed. The mouse is followed only while the key is down.
- **The text goes in through the clipboard and Ctrl+V**, and the clipboard gets its contents back. The text is
  marked so that the clipboard history (Win+V), the cloud clipboard and clipboard managers leave it out.
- **An app that runs as administrator gets nothing typed**, because Windows forbids it to a normal app. If it
  is in front when the text is ready, the text stays on the clipboard and the display says so.
- **Password fields are recognized through UI Automation**, which screen readers use. The question runs
  on its own thread with a limit of 0.4 seconds. An app that has just got the text may be busy with it, so
  then it is asked up to four times. Without an answer the text is typed but not kept.
- **The display is a window of our own** that takes neither clicks nor the keyboard, drawn in memory
  (`UpdateLayeredWindow`).
- **`dictation/mod.rs` stays one for both systems.** `#[cfg_attr(windows, path = "windows/….rs")]` picks the file
  that has the same functions for Windows. Do not split the logic above them.

## Alternatives

| Instead of | Considered | Why not |
|---|---|---|
| Raw Input | A low-level keyboard hook | Every key press of the user would wait for mojiroku, and Windows drops a hook that is slow without a word |
| Raw Input | Asking for the state of the key all the time | Uses power all day and misses short presses |
| Clipboard and Ctrl+V | Typing with `KEYEVENTF_UNICODE` | Long texts come in one by one, some apps lose or change characters, and Enter in a chat sends the message |
| Clipboard and Ctrl+V | Text Services Framework | An input method that the user has to install and choose |
| Our own window | A Tauri window | A web view of over 50 MB for a small picture, and it can take the keyboard from the app in front |
| Our own drawing | Direct2D | More code against COM than the few round shapes need |

## Consequences

- Files that lie nowhere yet, such as a copied attachment of a mail, are gone from the clipboard after a
  dictation. Their app hands them over only while it has the clipboard.
- An app that shows its password fields to nobody is not recognized. This holds for screen readers as well.
- While an app that runs as administrator is in front, Windows most likely hides the keyboard from us, so a
  single key does nothing there, without a message. A combination works and leads to the message.
- Ctrl+Alt is AltGr. On a keyboard where AltGr types a letter with a key, choosing Ctrl+Alt with that key takes
  the letter away in all apps. The settings do not check this. Japanese and US keyboards have no such letters.
- A terminal in which Ctrl+V does not paste gets no text. The history has it.
- `windows/with_a_window.rs` tries keys, clipboard, password field and display with a real window, on the
  Windows machine of the CI. On a PC it takes the keyboard and the clipboard for a few seconds.
- `tauri-plugin-global-shortcut` is now part of the Windows build, so the keys that start and stop a recording
  work there too.
