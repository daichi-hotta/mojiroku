# ADR-0094: Copy the history to a folder and bring back only what is missing

- Date: 2026-12-29
- Status: Accepted
- Related: [ADR-0072](ADR-0072_Keep_a_history_of_dictations_in_a_database_of_its_own.md), [ADR-0079](ADR-0079_Change_the_bundle_ID_to_com.daichihotta.mojiroku.md), [ADR-0092](ADR-0092_Keep_minutes_in_a_folder_of_the_user.md)

## Context

Everything lives in one folder on one computer. A deleted recording was gone, and moving to a new computer meant
copying a hidden folder by hand. The history can now delete many recordings at once, which makes a slip worse.

## Decision

- **A backup is a plain folder** in a place that the user chooses each time: `mojiroku 2026-12-30` with
  `mojiroku.db` and, if wanted, `recordings/` (`crates/mojiroku-core/src/backup.rs`). Only the folder dialog of the
  system names the place, and the app does not remember it.
- **The database is copied with `VACUUM INTO`**, then its search index is put in order and it is packed again. What the
  user deleted is not in the copy, neither in unused pages nor in the index.
- **The audio is copied first and the database last.** A recording deleted during the copy is taken out again, and one
  that was made meanwhile is added. The files of a recording are held only until they are open, so that a long copy
  keeps nobody waiting.
- **Terms and summary templates go along** in `terms-and-templates.json`, because they are the user's own words and are
  not in the database. They are read last, so that they fit the minutes made during the copy. A folder without the
  file, or with a damaged one, still brings its recordings back, and the app says when it is damaged. If the terms or
  templates cannot be read for the backup, it is made without them, the message says so, and the file notes it for the
  day it is used.
- **Bringing back only adds.** Recordings that the app does not have come back with everything that belongs to them,
  under their old ID. A recording that is here stays as it is, whatever the backup says. The app asks first and says how
  many there are. All of them come back or none. Terms and templates are added after them, below those that are here
  and only as many as fit. The question says how many do not. If they cannot be saved, the recordings stay and the
  message says so. A template with a known ID is not added again. One with the same name and text under another ID is,
  because the minutes that come back know their template by its ID.
- **A person saved on both computers becomes one.** Two entries for one voice would leave neither clearly the nearest,
  and nobody would be named by voice any more. Somebody who comes with a backup and has the name and the voice of a
  person who is here is joined with that person. The voices must agree as much as for naming by voice (ADR-0058).
- **The tables are read from the database, not from a list** (`store/backup.rs`): every table with a `recording_id` goes
  along. `jobs`, `minutes_files` and `minutes_files_owed` stay out of the copy, because they belong to one computer. A new
  table that must stay out has to be named there. The test for the return fails until it has a row of each table.
- **An older backup is brought to the tables of today in a copy**, never in the folder of the user. A backup of a newer
  version is refused, and so is a database that is in use, because its latest changes are in a second file.
- **Nothing is left of work that fails or is stopped.** The folder has a hidden name until it is complete. Quitting
  stops the copy and waits until it has tidied up. Audio that comes back waits in `recordings/.incoming`, which the app
  empties at the start.

## Alternatives

- Replacing the whole history: a wrong click would lose everything made after the backup.
- One packed file: a disk with FAT32 takes no file over 4 GB, and the user could not look at the audio.
- Backups on a schedule: a disk is often not connected, and a synced folder would send the audio without a click.
  Time Machine already does this for people who want it.
- Encryption: a lost password would lose the backup. An encrypted disk image or disk does it for those who need it.

## Consequences

- A backup holds the voice embeddings and is not encrypted. Settings and the privacy policy say so.
- A recording that somebody asked to have deleted stays in older backups. The privacy policy says so.
- The dictation history and the other settings are not in a backup.
- A term or a template that was deleted here comes back too. The question says how many there are.
- A recording that comes back no longer knows its file in the folder for minutes (ADR-0092). The next save writes a
  new file beside the old one.
- A person of the speaker library comes back only with a recording that knows them.
- After a crash in the middle, a hidden folder can stay in the place that the user chose.
