# ADR-0072: Keep a history of dictations in a database of its own

- Date: 2026-12-24
- Status: Accepted
- Amends: [ADR-0065](ADR-0065_Dictate_into_other_apps_without_a_language_model.md) ("Nothing is saved")
- Related: [#479](https://github.com/daichi-hotta/mojiroku/issues/479)

## Context

ADR-0065 kept nothing of a dictation. If the text went into the wrong window, or Whisper misheard a
word, the user had to say it again. Other dictation apps keep a history on the device, and Aqua Voice
also keeps the audio for up to three days.

People dictate messages and notes that they would not put into a meeting transcript. So the history
must be easy to see, to turn off and to delete, and no other part of mojiroku may read it.

## Decision

- **An entry has the text, its language, the time, the name of the app, and the audio.** The audio is a
  WAV file at 16 kHz, the sound that Whisper heard. It is deleted after 3 days: mojiroku looks at the
  start and then every five minutes, by the time of the file, so also if the database cannot be opened.
  The text stays until the user deletes it.
- **The history has its own file, `dictations.db`.** The MCP server, "Ask" and the search over
  recordings open `mojiroku.db` and nothing else, so they cannot read a dictation by mistake. An older
  `mojiroku-mcp` also keeps working, because the schema of `mojiroku.db` does not change.
- **A deleted text is overwritten.** SQLite otherwise leaves it in the free pages of the file
  (`secure_delete`).
- **Nothing is saved if macOS reports a password field** at the press, at any time while the user
  speaks, or when the text is typed, nor for a recording that was thrown away. The log holds neither
  text nor audio.
- **An entry and its audio come and go under one lock.** Otherwise a dictation that is saved while the
  history is deleted would leave its audio behind.
- **Saving comes after the typing and on another thread.** If it fails, the text is in the app all the
  same. A text that could not be typed is saved too, with a note that it was not.
- **The history is on by default, and a switch turns it off.** Then nothing new is saved, and mojiroku
  asks whether to delete what is there. Whoever used dictation before sees a notice once on its page,
  and nothing is saved until then, because mojiroku had promised to save nothing.
- **A second transcript takes the slower, more careful path for recordings,** in the language of the
  first. It waits its turn like other heavy work, and it stops when the user says so or leaves the page,
  because no dictation can start meanwhile. It changes the entry only if the user chooses it. A
  correction by hand changes the entry and nothing in the other app. Its new words are offered as terms
  (ADR-0059), at most three, so that Whisper hears them better the next time.

## Alternatives

| Alternative | Why not |
|---|---|
| A table in `mojiroku.db` | Every reader of that file would have to leave it out, and a new schema version makes an older `mojiroku-mcp` refuse the file |
| Text only | A misheard word is the most common reason to look back, and only the audio can settle it |
| Off by default | The history helps most after a text was lost, and then it is too late to turn it on |
| Keep the audio until the user deletes it | About 2 MB for each minute of speech, and a voice is more personal than its text |

## Consequences

- The privacy policy says what is kept, for how long, and how to delete it.
- Time Machine copies the history like all other data of the app.
- A backup or a copy of `mojiroku.db` alone does not have the dictations.
- The audio stays in memory until the end of a dictation, about 77 MB for the longest one of 20 minutes.
- macOS reports a password field for the whole Mac, not for one app. While an app holds that state, for
  example a terminal with "Secure Keyboard Entry", dictation types but saves nothing.
- On a Mac that is off for more than 3 days, the audio stays until mojiroku starts again.
