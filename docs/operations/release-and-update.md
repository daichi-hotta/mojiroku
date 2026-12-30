# Releases and in-app updates

At launch, mojiroku checks for a newer release. Users can click the banner to
download the update, replace the app and restart (roadmap phase 5).
Early beta builds without the updater need one manual install from
[the download page](https://mojiroku.com/download). The first notification
appears when the next version ships.

Windows builds do not check. The Microsoft Store installs their updates
([ADR-0087](../decisions/ADR-0087_Offer_mojiroku_for_Windows_in_the_Microsoft_Store.md)).

## How the Tauri v2 updater works

| Location | Responsibility |
|---|---|
| `src-tauri/Cargo.toml` | Version 2 of `tauri-plugin-updater` and `tauri-plugin-process` |
| `frontend/package.json` | `@tauri-apps/plugin-updater` and `@tauri-apps/plugin-process` |
| `src-tauri/tauri.conf.json` | Enable `bundle.createUpdaterArtifacts` and set endpoints and public key under `plugins.updater` |
| `src-tauri/src/lib.rs` | Register the updater and process plugins. Windows builds leave the updater out. CI skips it with `MOJIROKU_NO_UPDATE_CHECK=1` ([usage counts](./usage-numbers.md)). |
| `src-tauri/capabilities/default.json` | Grant `updater:default` and `process:allow-restart` |
| `frontend/src/lib/updater.ts` | `checkForUpdate()` and `downloadAndApply()` |
| `frontend/src/features/update/UpdateBanner.tsx` | Check at startup and show a floating banner in App.tsx |

The initial implementation passed `npm --prefix frontend run build` and `cargo check -p mojiroku`.

## 1. Signing keys

The updater already has a key (ID `1A7458C0EE859094`, public key starts with
`dW50cnVzdGVk`). For reference, the interactive setup command was

```bash
npx tauri signer generate -w ~/.tauri/mojiroku.key
```

Copy the contents of `~/.tauri/mojiroku.key.pub` directly into `plugins.updater.pubkey`.
The file already encodes the two minisign lines in base64. Encoding again breaks
verification. Development builds can compile with a placeholder because the app
handles failed checks silently. Releases need the matching key.

Keep the private key and password out of Git. Supply them at build time.

```bash
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/mojiroku.key)"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="********"
```

In repository **Settings → Secrets**, configure both variables above and
`RELEASES_REPO_TOKEN`. Use a fine-grained personal access token with **Contents:
Read and write** only on `daichi-hotta/mojiroku-releases`. The default
`GITHUB_TOKEN` cannot write across repositories. A read-only token passes
`gh release view` on a public repository but fails at `gh release create`
with HTTP 403, “Resource not accessible by personal access token”.

Apple credentials are `MOJIROKU_APPLE_*` secrets in the `signing` environment,
restricted to `develop` and `main` (#176). **Run release dry runs on main.**
Agent merges to develop may lack human review (ADR-0049), and the release workflow
still builds and signs in one job.

## 2. Publish a release

Bump `version` in `src-tauri/tauri.conf.json` and merge into `main` via PR.

The same PR needs the release notes twice. The build of the site, which CI runs for every PR into
`main`, fails when the new version misses one of them.

| File | Used for |
|---|---|
| `docs/release-notes/vX.Y.Z.md` | English text of the GitHub release and of `mojiroku.com/en/changelog/` |
| `docs/release-notes/ja/vX.Y.Z.md` | Japanese text of `mojiroku.com/changelog/`. Its `date` is the release date shown in both languages. |

The `date` is the day of the merge into `main`, in Japan time. Check it right before merging, because
the notes are often written days earlier. The website goes live a few minutes after the merge, and the
download follows when `release.yml` is done.

GitHub Actions runs `.github/workflows/release.yml`. You can also use `workflow_dispatch`.

1. **gate** on Ubuntu compares the version with `HEAD^`. It skips unchanged versions
   and versions already published to `mojiroku-releases`.
2. **build-publish** on Apple Silicon (`macos-26`) runs `scripts/build-sidecar.sh`
   and `npm run tauri build` with signing secrets. Look in the workspace root under
   `target/release/bundle/` for `dmg/*.dmg`, `macos/*.app.tar.gz` and its `.sig`.
   - Rename the files to `mojiroku-macos-aarch64.dmg` and `mojiroku-macos-aarch64.app.tar.gz`.
   - Generate `latest.json` with `scripts/make-updater-manifest.sh`. Copy the signature verbatim.
   - Run `minisign -V` against the configured public key. Stop on failure.
     A mismatch would silently prevent updates for v0.2.0 users.
   - Upload the disk image, archive and manifest to a draft release. Set
     `--draft=false` only when all three are ready. The latest URL keeps serving
     the previous release until then. Drafts and prereleases are excluded.
3. **Delivery** uses `landing/worker/releases.ts` at `mojiroku.com/updater/latest.json`.
   The Worker reads `latest.json` from the `mojiroku-releases` R2 bucket when available.
   Otherwise it proxies `releases/latest/download/latest.json` with HTTP 200
   (ADR-0055, R2 upload #213). Users on v0.2.0 or later get the notification
   without a website deployment. See [usage counts](usage-numbers.md).

### Deployment constraints

- Keep `landing/public/updater/latest.json` out of the static assets. Without
  `run_worker_first`, a matching file takes precedence over the route. This
  pinned users to a stale version during rollout ([ADR-0020](../decisions/ADR-0020_自動リリースパイプライン.md)).
- Use `macos-26`. The macOS 14 runner lacked the SDK required by `apple-metal`
  via `screencapturekit 8.0`. Public repository runners are free
  ([ADR-0027](../decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md)). Private builds previously incurred a 10× minutes multiplier.
- Add `darwin-x86_64` only when Intel support ships. Currently we support aarch64.

### Initial rollout on 2026-06-30

We ran `workflow_dispatch` with `dry_run` to verify signing and save artifacts
without publishing. We released 0.3.0 with the first manifest asset and verified
HTTP 200 with `curl -IL .../releases/latest/download/latest.json`. We added the
Worker route, ran `npx wrangler deploy`, removed the static manifest and deployed
again. The installed 0.2.0 app showed the notification, downloaded and relaunched
on 0.3.0.

The first publish failed with HTTP 403. We recovered by downloading the saved
artifacts and using the owner's authorized `gh release create -R daichi-hotta/mojiroku-releases ...`
without rebuilding. Granting the token write access fixed subsequent runs.

## 3. Before opening a release PR

On pushes to `develop`, **Signed build** (`signed.yml`) builds a signed and notarized
disk image using the release process. The Mac checks take about 90 minutes.

| Job | Checks |
|---|---|
| `sign` | Signature, notarization, stapled ticket and Gatekeeper via `scripts/ci/verify-notarized.sh` |
| `try` | Install in Applications, pass `spctl`, launch without warnings and stay open for 15 seconds |
| `app-e2e` | Use `eval/app/run.py` to record with the mic, visit History and return via the recording indicator, transcribe and create minutes. For online meetings, check remote speech and speakers, mic track, duration at stop, live captions and audio leakage. |
| `release-checks` | Compare with main and list manual checks in the run summary |

### Read the review findings left on agent PRs

Agent PRs merge with open P2 findings (ADR-0049), and nobody has read those yet. List the ones that
came in since the last release.

```bash
python3 scripts/agent/open_findings.py
```

The list starts at the commit that released the current version, so a merge into `main` without a
release does not empty it. The next list starts after this release, so run it once more right before
merging the release PR, with the head branch of that PR as the argument
(`open_findings.py <branch>`). Agent PRs that merged after the first look are new on it. If the
release PR comes from `develop` itself, set `AGENT_AUTO_MERGE` to `off` from that second look until
the merge.

- [ ] Check each finding against the current `develop`. A later PR may have fixed it, and a reply
      on the comment may already settle it.
- [ ] Fix the ones worth fixing together in one PR into `develop`, before the release PR. Pay most
      attention to findings that a user would run into in normal use: the review sometimes rates a
      P1 as a P2.
- [ ] Drop the rest. No issue is needed.

### Test audio leakage

On 2026-12-20 we confirmed that screen capture on the runner picks up every
process across devices and channels (see `eval/app/README.md`). To test ADR-0050,
save a short meeting, stop transcription and replace its two tracks before
starting transcription again.

- Mic track: four local sentences, then remote speech 20 dB quieter.
- System track: silence during the local turn, then remote speech.

Check the `meeting crosstalk` log for a known local voice level and `dropped` of at
least one. No remote turn should be attributed to “You”. Each side's character
error rate (CER) must be at most 0.25. Separate meeting tests in `ci.yml` and
`app-e2e` verify capture from the microphone and system.

### Review the build

- [ ] Check that all Signed build jobs passed for the release PR's head commit.
      Only one run executes at a time. The latest pending commit replaces older
      pending runs, which appear as cancelled. Human pushes limited to ignored
      paths such as docs or landing may skip the workflow. Agent merges always
      trigger it. If the head has no run, select **Run workflow** on develop.
- [ ] Read **Manual pre-release checks** in the summary. If it says **None**,
      open the PR. Otherwise run only the listed checks from the table below.

Use the disk image in `mojiroku-signed-<sha>` matching the PR head. It expires
after seven days. Delete your test recordings when finished.

| Check | Trigger in `scripts/ci/release_checks.py` | What to verify on a Mac |
|---|---|---|
| permissions | Changes to system_audio.rs, system_audio/screen_capture.rs, mic.rs, mic/macos.rs, Info.plist, entitlements.plist, MeetingView.tsx, bundle ID, macOS bundle settings, screencapturekit, cpal, coreaudio-rs or coreaudio-sys | Follow the permission test below. The runner already has permissions. |
| real-microphone | mic.rs, mic/macos.rs, cpal, coreaudio-rs or coreaudio-sys | Speak for a minute and check the transcript. The runner uses BlackHole. |
| metal-summary | mojiroku-llm, summaries, model selection, hardware.rs or llama-cpp | On a Mac with at least 16 GB, check that Settings selects Qwen3.5-9B and create minutes. The 7 GB runner uses 4B on CPU. |
| speed | Transcription, voice activity detection, mojiroku-stt, mojiroku-core/Cargo.toml, vendor/whisper-rs-sys, whisper-rs, transcribe-cpp or transcribe-cpp-sys | Record a few minutes online. Log the processing time below and compare with the previous run. The three-core VM cannot predict device speed. |
| dictation | src-tauri/src/dictation, shortcuts.rs, tray.rs, src-tauri/sounds, src-tauri/src/mic.rs, src-tauri/src/mic/macos.rs, settings.rs in src-tauri, dictation.rs and dictation/ in mojiroku-core, the Dictation page and its settings, RecordKeys.tsx, KeyRecorder.tsx, bundle ID, macOS bundle settings, cpal, coreaudio-rs, coreaudio-sys, objc2-app-kit, objc2-core-graphics, tauri-plugin-global-shortcut, global-hotkey or anything under speed except mojiroku-stt, transcribe-cpp and transcribe-cpp-sys | Turn on dictation on its page in the sidebar and give the permission as the screen says. On macOS 27.3 or later, first pick Choose Apps, where the screen must still ask, and then Override System Protections. Dictate a sentence with a correction into two other apps, one of them a browser and one in full screen, once with the right ⌘ and once with a combination of keys. Check that the display at the bottom follows the voice, rolls up into another shape each time and closes into a text cursor, that a sound marks the start and the end unless Settings turns it off, that the text appears at the cursor, that the clipboard is as before, and that ⌘C and ⌘Tab with the right ⌘ still work and type nothing. The display may appear for a moment, with its two sounds. Check that the page lists each text, plays its audio and transcribes it again, and that what is dictated into a password field is not in the list. Choose keys for recording in the settings and press them twice in another app: a recording starts, then it is saved. |
| data-move | app_data.rs in mojiroku-core (it has the bundle ID), data_folder.rs, guide.rs in dictation, secrets.rs, keyring, security-framework or security-framework-sys | Follow the data move test below. The runner has no meetings, no saved key and every permission. |

For the data move test (ADR-0079), use a Mac with mojiroku 0.13.0 or earlier from the website, with
meetings, dictation switched on, a saved key and Claude Desktop connected. Back up
`~/Library/Application Support/com.daichi0812.mojiroku`. Start a recording and open the app of the disk
image without quitting mojiroku. It has to say that mojiroku is already running. Choose Cancel, because
Continue would move the data and ask about dictation here already. Stop the recording and quit mojiroku.
Open its permission for dictation in System Settings and leave that open. Replace the app in Applications
with the new one, as the update does, and start it. Check that:

- the recording is in the history with its sound
- the meetings and the settings are still there, and the old data folder is a link to the new one
- System Settings quits, and dictation asks for its permission and works after it
- macOS asks once for the key, and the service works
- Claude Desktop still finds the meetings
- the release notes say that macOS asks for the permissions once more

For the permission test, run `tccutil reset Microphone com.daichihotta.mojiroku`
and `tccutil reset ScreenCapture com.daichihotta.mojiroku`. Start an in-person
recording from Home. Grant microphone access and check that recording begins.
Start an online meeting. Follow the system audio prompt to System Settings,
enable mojiroku and return. If recording does not start, restart mojiroku and retry.

| Date | Version (commit) | Mac | Summary model | Meeting duration | Transcription time |
|---|---|---|---|---|---|
| | | | | | |

## 4. After publishing

Verify an update from the previous version on a Mac. Keep these distinctions in mind.

1. CI must stop if either the independent minisign check or the Apple signature
   check fails. Adding Developer ID and notarization kept the updater key unchanged (ADR-0022).
2. The updater downloads `.app.tar.gz`, checks its signature, replaces the app
   and restarts. The archive contains the notarized, stapled app and needs no
   further signing. The disk image is for manual installation.
3. Set `bundle.createUpdaterArtifacts: true` in Tauri v2 to generate the archive and signature.
4. The updater fetches files directly over HTTP. Browser quarantine did not recur
   in the unsigned 0.2.0 to 0.3.0 test on 2026-06-30.
5. Moving from ad hoc signing in 0.3.x to Developer ID prompts once more for mic
   and screen recording access. The stable identity preserves permissions on later updates.
   The new bundle ID gives that up once: after an update from 0.13.0 or earlier macOS asks for every permission
   again (ADR-0079).

### Verification on 2026-06-30

The notification, download and restart succeeded. The app showed 0.3.0 without
a Gatekeeper “damaged” warning. The archive returned HTTP 200 and the manifest
reported 0.3.0.

```bash
curl -IL https://github.com/daichi-hotta/mojiroku-releases/releases/latest/download/mojiroku-macos-aarch64.app.tar.gz
curl -s https://mojiroku.com/updater/latest.json | jq .version
```

Also check that offline requests and Worker 503 responses fail quietly.

## Release verification (2026-09-06, v0.5.7 to v0.6.0)

[v0.6.0](https://github.com/daichi-hotta/mojiroku-releases/releases/tag/v0.6.0) was
published from source commit `9338e8bbcc56d51bf3517c2be580cfae1cbfa64e` by
[release run 34030466995](https://github.com/daichi-hotta/mojiroku/actions/runs/34030466995).
The main merge tree matched the locally validated and signed dry-run source tree.

| Check | Result |
|---|---|
| Public app archive and DMG | Digests match GitHub assets; Apple signatures, notarization and Gatekeeper checks pass |
| Public updater endpoint | Serves 0.6.0; manifest matches the release asset; updater signature verifies against the embedded public key |
| In-app update | Published v0.5.7 copy detected 0.6.0, downloaded, installed and relaunched; About shows 0.6.0 |
| Fresh DMG installation | Copied to a separate location and launched on the same Mac with the existing profile |
| Installed executables | App and both sidecars match the published updater archive through both installation paths |
| Existing data | Recordings, transcript segments and jobs unchanged against a pre-launch SQLite backup |

![About window after the public v0.5.7 to v0.6.0 update](../images/v0.6.0-update-confirmation.png)

Application copies were used for validation; this was not a new macOS user profile.
The original missing-text report in #87 remains open for confirmation through real
meeting use after release. It is not claimed fully resolved by these installation checks.
