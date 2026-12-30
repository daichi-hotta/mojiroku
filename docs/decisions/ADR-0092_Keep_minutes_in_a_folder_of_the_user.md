# ADR-0092: Keep minutes in a folder of the user

- Date: 2026-12-29
- Status: Accepted
- Related: [ADR-0012](ADR-0012_設定永続化とBYOKキーチェーンと要約分岐.md), [ADR-0089](ADR-0089_Make_minutes_automatically_only_when_the_user_turns_it_on.md)

## Context

People who keep their notes in Obsidian or in plain files had to export every meeting by hand. The share menu
already makes a Markdown file with front matter, the minutes and the transcript.

## Decision

- **The user chooses one folder in Settings, and none is chosen by default.** Only the folder dialog of the system
  sets it. `set_settings` keeps the stored value, so the web view can never name a path, as with exports.
- **New or corrected minutes write the file.** Leaving the page of a recording, a finished job, a new title and tags
  changed in the history bring a file up to date that is already there (`frontend/src/lib/minutesFolder.ts`). So does a
  change that was made on the page but saved only after it was left. None of them makes a file, so old recordings do not
  fill the folder. The user can choose recordings in the history and save their minutes too. Quitting does not leave the
  page, so the next start looks at the recording that was open.
- **The tags of the user are in the front matter, and in no other export** (`recording_tags`, schema v20).
  Obsidian sorts notes by them, which is what the folder is for, and the exported Markdown is the same text. AI services
  and MCP clients do not get them: a tag can name a client or a person, and neither minutes nor answers need it. A tag
  is written in the form that Obsidian takes, so a space becomes a hyphen.
- **What has to be written is owed from the moment of the change** (`minutes_files_owed`, schema v20) until it is
  written, so quitting or a disk that is not connected loses nothing. The next start, the next save that works and the
  choice of another folder write it. New minutes go into the folder chosen by then, and giving up the folder drops
  them. An update belongs to one file and waits until its folder is chosen again. Every change has a number, and a save
  settles only the changes that were made before its text was read.
- **The app deletes no file and writes over none that somebody changed** (`export/minutes_file.rs`). It remembers the
  name and the SHA-256 of what it wrote (`minutes_files`, schema v19). A changed file stays, and new minutes get a file
  with a number beside it. A file that the user deleted comes back only with new
  minutes or when the user saves it from the history. The app looks at the file again right before the new one takes
  its place. No system offers both steps as one, so a moment remains in which a change by another program can be lost.
- **Each folder has its own files**, so going back to an earlier folder finds the ones from before.
- **A file keeps the date in its name and in its front matter**, the day on which the recording began where the user
  was at the first save.
- **A folder is tried before it is stored**, with a hidden file that the app takes away again.
- **An untouched file follows the title**, because the automatic title often comes after the minutes.

## Alternatives

- A mark in the front matter in place of the table: everybody would see it in their notes, and finding the file of a
  renamed recording would mean reading the whole folder.
- Writing to the folder at every change: a sync service would send each step of a correction.

## Consequences

- The files stay when a recording is deleted. Settings and the privacy policy say so.
- A synced folder sends the minutes to its service. This is the choice of the user, and Settings says it.
- The note of the user is not in the file, as in every export.
- A folder that is not there, for example on a disk that is not connected, is an error with a message. It is never
  created.
