# ADR-0079: Change the bundle ID to com.daichihotta.mojiroku

- Date: 2026-12-25
- Status: Accepted (@daichi-hotta chose the new ID and the version after 0.13.0 on 2026-12-25)
- Amends: [ADR-0022](ADR-0022_AppleDeveloperID署名とnotarization.md) (a stable identity keeps the
  permissions of macOS; this change gives that up once)

## Context

The bundle ID was `com.daichi0812.mojiroku`, after an old account name. mojiroku still has few users, so a
change costs the least now. Later it gets harder: the App Store, for example, fixes the ID with the
first build.

For macOS an app with another bundle ID is another app. These things hang on it:

| What | Consequence of a change |
| --- | --- |
| `~/Library/Application Support/<ID>/` | Meetings, settings and models seem to be gone |
| `~/Library/WebKit/<ID>/` | Six display preferences start anew |
| Permissions (microphone, screen recording, accessibility, notifications) | The user gives them again |
| Keychain | Items belong to the signature that saved them, and it contains the ID |
| `mojiroku-mcp` | Looks for the database at a fixed path |

The updater does not look at the ID. It checks its own signature and exchanges the app in place, so
the change reaches users through a normal update.

## Decision

- **The new ID is `com.daichihotta.mojiroku`**, after the owner of the repository. It fits an iPhone app
  too, which shares the ID if it joins the same App Store record. It is written down in
  `tauri.conf.json` and `mojiroku_core::app_data`; a test compares the two.
- **The app renames the data folder at its first start**, before the first window opens. A rename on one
  volume takes no time and no space, also with several GB of models. No path is stored in the database.
- **The old name stays as a link to the new folder.** MCP clients that were given the path of the database,
  a server that still runs, and going back to an older version keep working.
- **If the rename fails, the app goes on with the old folder** and tries again at the next start. It never
  starts with an empty history while the old one exists, also if that is a link to a disk that is not there,
  and it never replaces a history in the new folder.
  A new folder without a history makes room: it gets the ending `.unused`.
- **A mark in the folder, `.new-bundle-id`, says that the move is not finished.** The app writes it before the
  rename and removes it once the user has answered the question about dictation and System Settings has quit
  (see below). A start that is interrupted is
  thereby made up for by the next one. If the mark cannot be written, nothing moves.
  If the rename failed, the mark stays and says that the user was told, so later starts try the rename again
  without quitting System Settings or asking once more.
- **The new version does not start next to another mojiroku, old or new.** For macOS they are two apps, so both could run and
  the new one would delete the recording that the old one is making. It waits five seconds, because an update
  starts it just before the old one ends, and then asks the user to quit the other one. A forgotten copy of
  an old version can still start later, next to the new one. It empties `recordings/.spool`, so the new
  version records to `recordings/.recording-now`. Such a copy also starts the job again that the new version is
  working on. We accept that: the published versions cannot be changed, and it takes an old copy, opened by
  hand during a job.
- **`mojiroku-mcp` moves nothing.** An update restarts it before the app, so it reads the old folder until
  the app has moved it.
- **Saved keys are copied when they are first needed.** macOS then asks the user whether mojiroku may read
  the old item. The copy belongs to the new ID, so it asks once for each key. After a refusal the app
  treats the key as missing and does not ask again, and the user can enter it once more. It leaves the old
  item alone, because an older version may still need it, so the privacy policy names both Keychain services
  for those who want to remove everything. The two short-lived Google tokens are not copied, because the
  refresh token gets new ones.
- **Deleting a key deletes the old item too**, by name and without reading it. If macOS does not allow that, a
  note in the new item keeps the old key from coming back.
- **A user of dictation is asked for its permission again** at the first start. A shortcut of a single held
  key does nothing at all without it. The app asks for the other permissions when they are needed, as before.
- **The first start quits System Settings**, and so does the button that asks for the permission for dictation,
  where macOS has no dialog of its own for it (27.3 and later).
  Until System Settings quits, it keeps the old ID for the path of the app and saves every permission added
  with "+" under it (seen on macOS 27.3 on 2026-12-28). mojiroku then never gets the permission, and the
  list shows it as allowed.
  If System Settings does not quit, for example because it asks for a password, the next start tries again.
- **Only a build with the new ID moves data and copies keys.** A trial build has its own ID and must not take
  the data or the keys of the installed app.

## Alternatives

| Alternative | Why not |
| --- | --- |
| Keep the old ID | Costs nothing now, and more with every user if it has to change after all |
| `com.mojiroku.app` | Tauri warns: `.app` is also the extension of an app bundle on macOS |
| `com.mojiroku.desktop` | Would be wrong on an iPhone |
| Keep the old data folder under the new ID | No move, but the old name would stay visible in Finder and in every guide |
| Copy the folder instead of renaming it | Needs twice the space, and two histories that drift apart |

## Consequences

- After the update users give the permissions once more. The release notes have to say so.
- Going back to an older version works for the data. Keys saved after the change are unknown to it.
- An entry of the old ID can stay in the lists of System Settings. The release notes tell the user to remove it.
- **Check on a real Mac before the release**: an update from 0.13.0 with data, dictation switched on, a saved
  key and System Settings open. `scripts/ci/release_checks.py` lists it.
- `eval/app/run.py` starts the app with its data in the old folder, so CI tests the move on macOS each time.
