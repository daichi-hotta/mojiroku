#!/usr/bin/env python3
"""List the manual pre-release checks that a release still needs (docs/operations/release-and-update.md, section 3).

The signed build (.github/workflows/signed.yml) runs the app E2E on the notarized app, so a
release needs a person on a real Mac only when it changes what no hosted runner can show. This
compares the release commit with what main has now and names those checks; with none, the
release needs no manual check.

    python3 scripts/ci/release_checks.py [base] [head]     (default: origin/main HEAD)

Prints a Markdown section, also to GITHUB_STEP_SUMMARY when set. Always exits 0: the result
is advice for the release PR, not a gate.
"""

from __future__ import annotations

import fnmatch
import json
import os
import subprocess
import sys

# Recordings and dictation both depend on these.
TRANSCRIPTION = [
    "crates/mojiroku-core/src/stt/*",
    "crates/mojiroku-core/src/vad/*",
    "crates/mojiroku-core/Cargo.toml",
    "vendor/whisper-rs-sys/*",
]
WHISPER = {"whisper-rs", "whisper-rs-sys"}
MICROPHONE = {"cpal", "coreaudio-rs", "coreaudio-sys"}

# (check, what a person does, paths whose change needs it, Cargo.lock packages whose version
# change needs it). fnmatch's * also matches /. Keep the steps in step with section 3.
CHECKS = [
    (
        "permissions",
        "Reset the microphone and screen recording permissions with tccutil, then start a microphone"
        " recording and an online meeting: each permission dialog appears, System Settings opens, and"
        " recording starts after allowing it. The runner image grants both from the start.",
        [
            "src-tauri/src/system_audio.rs",
            "src-tauri/src/system_audio/screen_capture.rs",
            "src-tauri/src/mic.rs",
            "src-tauri/src/mic/macos.rs",
            "src-tauri/Info.plist",
            "src-tauri/entitlements.plist",
            "frontend/src/features/meeting/MeetingView.tsx",  # PermissionGate
        ],
        {"screencapturekit", *MICROPHONE},
    ),
    (
        "real-microphone",
        "Record from the Mac's own microphone for a minute and read the transcript. The runner's"
        " microphone is BlackHole.",
        ["src-tauri/src/mic.rs", "src-tauri/src/mic/macos.rs"],
        MICROPHONE,
    ),
    (
        "metal-summary",
        "On a Mac with 16 GB or more, check that Settings shows Qwen3.5-9B and make minutes. The runner"
        " has 7 GB, picks the 4B model and runs it on the CPU.",
        [
            "crates/mojiroku-llm/*",
            "crates/mojiroku-core/src/summarize/*",
            "crates/mojiroku-core/src/models/*",
            "crates/mojiroku-core/src/hardware.rs",
        ],
        {"llama-cpp-2", "llama-cpp-sys-2"},
    ),
    (
        "speed",
        "Record a meeting of a few minutes and add its transcription time to the table in section 3."
        " The runner is a 3-core virtual machine, so its times say nothing about a real Mac.",
        [*TRANSCRIPTION, "crates/mojiroku-stt/*"],
        {*WHISPER, "transcribe-cpp", "transcribe-cpp-sys"},
    ),
    (
        "dictation",
        "Turn on dictation on its page in the sidebar and give the permission as the screen says. On macOS 27.3 or later,"
        " first pick Choose Apps, where the screen must still ask, and then Override System Protections."
        " Dictate a sentence with a correction into two other apps, one of them a browser and one in full"
        " screen, once with the right ⌘ and once with a combination of keys. The display at the bottom"
        " follows the voice, rolls up into another shape each time and closes into a text cursor. A sound"
        " marks the start and the end, unless it is turned off on that page. The text appears at the cursor and the"
        " clipboard is as before. ⌘C and ⌘Tab with the right ⌘ still work and type nothing. The display"
        " may appear for a moment, with its two sounds. The page lists each text, plays its audio and transcribes"
        " it again. What is dictated into a password field is not in the list."
        " Choose keys for recording in the settings and press them twice in another app: a recording starts, then"
        " it is saved."
        " The runner cannot give the permission.",
        [
            "src-tauri/src/dictation/*",
            "src-tauri/src/shortcuts.rs",
            "src-tauri/src/tray.rs",  # The keys for recording end there.
            "src-tauri/sounds/*",
            "src-tauri/src/commands/settings.rs",
            "src-tauri/src/settings.rs",
            "src-tauri/src/mic.rs",
            "src-tauri/src/mic/macos.rs",
            "crates/mojiroku-core/src/dictation*",
            *TRANSCRIPTION,
            "frontend/src/features/dictation/*",
            "frontend/src/features/settings/*ictation*",
            "frontend/src/features/settings/components/*Key*",
        ],
        {
            "tauri-plugin-global-shortcut",
            "global-hotkey",
            "objc2-app-kit",
            "objc2-core-graphics",
            *MICROPHONE,
            *WHISPER,
        },
    ),
    (
        "data-move",
        "On a Mac with mojiroku 0.13.0 or earlier, with meetings, dictation switched on, a saved key and"
        " Claude Desktop connected, open this build while the old one is recording: it says that mojiroku is"
        " already running. Choose Cancel, because Continue would move the data here already. Stop the recording,"
        " quit the old one, open its permission for dictation in System Settings and leave that open, replace the"
        " app with this build and start it. The recording, the meetings and the"
        " settings are still there, and the old data folder is a link to the new one. System Settings"
        " quits. Dictation asks for its permission and works after it. macOS asks once for the key."
        " Claude Desktop still finds the meetings. The runner has no key, no meetings and every permission.",
        [
            "crates/mojiroku-core/src/app_data.rs",  # Has the bundle ID; a test compares it with the app's.
            "src-tauri/src/data_folder.rs",
            "src-tauri/src/dictation/guide.rs",  # Quits System Settings.
            "src-tauri/src/secrets.rs",
        ],
        # The app recognises a refused key by the error type of the crate that keyring uses.
        {"keyring", "security-framework", "security-framework-sys"},
    ),
]

# tauri.conf.json changes with every version bump, so only these keys count: a new bundle
# identifier or macOS bundle settings make macOS ask for every permission again.
IDENTITY_KEYS = ("identifier", "bundle.macOS")


def needed(paths: list[str], packages: set[str], identity_changed: bool) -> list[tuple[str, str, list[str]]]:
    """The checks to do and why: (check, steps, reasons)."""
    out = []
    for name, steps, patterns, crates in CHECKS:
        reasons = [p for p in paths if any(fnmatch.fnmatchcase(p, pattern) for pattern in patterns)]
        reasons += [f"Cargo.lock: {c}" for c in sorted(packages & crates)]
        if name in ("permissions", "dictation") and identity_changed:
            reasons.append("src-tauri/tauri.conf.json: bundle identifier or macOS settings")
        if reasons:
            out.append((name, steps, reasons))
    return out


def lock_versions(text: str) -> dict[str, set[str]]:
    """Package name -> versions in a Cargo.lock (enough of TOML for its [[package]] tables)."""
    versions: dict[str, set[str]] = {}
    name = None
    for line in text.splitlines():
        line = line.strip()
        if line == "[[package]]":
            name = None
        elif line.startswith("name = ") and name is None:
            name = line.split("=", 1)[1].strip().strip('"')
        elif line.startswith("version = ") and name is not None:
            versions.setdefault(name, set()).add(line.split("=", 1)[1].strip().strip('"'))
    return versions


def changed_packages(old: str, new: str) -> set[str]:
    a, b = lock_versions(old), lock_versions(new)
    return {name for name in a.keys() | b.keys() if a.get(name) != b.get(name)}


def identity(text: str) -> list:
    try:
        conf = json.loads(text)
    except ValueError:
        return [None]
    return [conf.get("identifier"), conf.get("bundle", {}).get("macOS")]


def git(*args: str) -> str:
    result = subprocess.run(["git", *args], capture_output=True, text=True)
    return result.stdout if result.returncode == 0 else ""


def report(base: str, head: str, e2e_result: str | None = None) -> str:
    paths = [p for p in git("-c", "core.quotePath=false", "diff", "--no-renames", "--name-only",
                            f"{base}...{head}").splitlines() if p.strip()]
    merge_base = git("merge-base", base, head).strip()
    if not merge_base:
        return f"### Manual pre-release checks\n\nCould not compare {head} with {base}; do every check in section 3.\n"
    packages = changed_packages(git("show", f"{merge_base}:Cargo.lock"), git("show", f"{head}:Cargo.lock"))
    conf = "src-tauri/tauri.conf.json"
    identity_changed = identity(git("show", f"{merge_base}:{conf}")) != identity(git("show", f"{head}:{conf}"))
    checks = needed(paths, packages, identity_changed)
    lines = ["### Manual pre-release checks", "", f"Compared {head} with {base} ({len(paths)} changed files).", ""]
    if e2e_result == "success":
        lines += ["The `app-e2e` job of this run did every other check of section 3 on the notarized app.", ""]
    elif e2e_result is not None:
        lines += [f"**app-e2e did not pass ({e2e_result}): run the Signed build again, or do every check in"
                  " section 3 by hand.** The list below is what remains once it passes.", ""]
    if not checks:
        lines.append("None: this release can ship without a check on a real Mac."
                     if e2e_result == "success" else "None beyond what app-e2e checks.")
    for name, steps, reasons in checks:
        lines += [f"- **{name}**: {steps}", f"  Because of: {', '.join(reasons[:8])}"
                  + (f" and {len(reasons) - 8} more" if len(reasons) > 8 else "")]
    return "\n".join(lines) + "\n"


def main(argv: list[str]) -> int:
    base = argv[1] if len(argv) > 1 else "origin/main"
    head = argv[2] if len(argv) > 2 else "HEAD"
    # The Signed build passes the app-e2e job's result; without it the caller checks that job.
    text = report(base, head, os.environ.get("APP_E2E_RESULT") or None)
    print(text)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as handle:
            handle.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
