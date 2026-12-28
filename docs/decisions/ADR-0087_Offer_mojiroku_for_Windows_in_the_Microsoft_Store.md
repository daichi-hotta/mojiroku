# ADR-0087: Offer mojiroku for Windows in the Microsoft Store

- Date: 2026-12-28
- Status: Accepted. The package is built and tried on a CI machine. The Store refused the first one at
  upload on 2026-12-28. Nothing has been submitted for certification.
- Related: [ADR-0084](ADR-0084_Build_mojiroku_for_Windows_without_dictation_first.md), [ADR-0053](ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md), [#194](https://github.com/daichi-hotta/mojiroku/issues/194)

## Context

Windows warns about an installer that is not signed. A certificate costs about $150 to $300 a year for an
individual in Japan, and the warning stays until enough people have installed the app. The updater inside
the app does not cover Windows either.

## Decision

- **Windows users get mojiroku from the Microsoft Store, as an MSIX package.** The Store signs the package,
  installs updates by itself, and costs an individual nothing. The app therefore does not look for a new
  version (`lib.rs`).
- **The package holds the same programs as the installer.** `scripts/pack-msix.ps1` puts them together with
  `src-tauri/windows/AppxManifest.xml`. The Windows workflow packs them, installs the package and starts
  the app and `mojiroku-mcp` (`scripts/ci/try-msix.ps1`). The unsigned installer stays for trials.
- **The name "mojiroku" is reserved for the account of the maintainer** since 2026-12-28. The manifest has
  the names that the Store gave. The reservation ends if nothing is submitted within three months.
- **The version in the Store is one major number ahead**: 0.13.0 is 1.13.0.0, and 1.0.0 will be 2.0.0.0.
  The Store refuses a version that starts with 0.
- **Claude starts `mojiroku-mcp` through an alias** in `%LOCALAPPDATA%\Microsoft\WindowsApps`. The folder of
  the package has the version in its name, so a path into it would break with the next update.
  The alias is an extension of the app itself. The Store refused the first package at upload, because
  the server was a second application there, hidden from the start menu (`AppListEntry="none"`).
- **Recordings, transcripts and settings stay when the app is removed**, as on macOS. They lie in
  `%USERPROFILE%\mojiroku\com.daichihotta.mojiroku`, because Windows deletes what a Store app writes to
  its app data. Someone who removes the app to repair it would otherwise lose every meeting. Whoever
  wants them gone deletes that folder. The models go with the app: they have several GB and can be
  downloaded again. `app_data::store_base_dir` and `resolve_models_dir` hold this rule.
  Small choices of the screen also go, such as the volume of the player or whether new recordings get
  speakers: the web view keeps them, and its folder lies in the app data. They fall back to the defaults.
- **Someone who used the trial installer keeps its history**, in the old folder. Only a Store app that was
  started before the installer goes on with its own folder. The installer was never published.

## What Windows does with the data

Seen on Windows Server 2022 and 2025 with a small test package:

| Case | Result |
|---|---|
| A new folder in `%LOCALAPPDATA%` | Lies in the folder of the package. Other programs do not see it. The programs of the package do, also when they are started from outside |
| A folder that was there before the package | Is used as it is, also for new files. So someone who had the trial installer keeps the history, in the old place |
| `claude_desktop_config.json` in the folder of Claude | Is really changed or created, so connecting Claude with one click can work |
| Removing the app | Deletes the folder of the package with everything in it. A folder from before stays |

## Alternatives

| Instead of | Considered | Why not |
|---|---|---|
| MSIX in the Store | The present installer in the Store | The Store lists it, but it must be signed with a certificate of our own, and updates stay our job |
| MSIX in the Store | A certificate and our own download | Costs money every year, and the warning stays at first |
| A folder in the home folder | The app data of the package | Nothing stays behind, but the meetings are lost with the app |
| A folder in the home folder | The documents | OneDrive may copy them to the cloud, and mojiroku promises that recordings stay on the computer |
| A folder in the home folder | Turning the redirection off (`unvirtualizedResources`) | Microsoft intends this for certain games and asks for a reason. The submission could be refused |

## Open

- The permission for the microphone, the sound of the PC and the graphics card inside the package need a
  real PC.
- An MSIX does not install WebView2. Windows 11 has it, an old Windows 10 may not.
- A `mojiroku-mcp` that Claude keeps running may hold up an update.
