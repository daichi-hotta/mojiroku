import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))

from unittest import mock  # noqa: E402

import release_checks  # noqa: E402
from release_checks import changed_packages, identity, needed  # noqa: E402


def names(*paths: str, packages: frozenset = frozenset(), identity_changed: bool = False) -> list[str]:
    return [check for check, _, _ in needed(list(paths), set(packages), identity_changed)]


LOCK = """
[[package]]
name = "cpal"
version = "0.15.3"

[[package]]
name = "serde"
version = "1.0.0"
dependencies = [
 "serde_derive",
]
"""


class NeededTest(unittest.TestCase):
    def test_ordinary_release_needs_nothing(self):
        self.assertEqual(names("frontend/src/features/detail/DetailView.tsx", "src-tauri/src/jobs.rs",
                               "crates/mojiroku-core/src/crosstalk.rs", "docs/x.md", "src-tauri/tauri.conf.json"), [])

    def test_permission_code(self):
        self.assertEqual(names("src-tauri/src/system_audio.rs"), ["permissions"])
        self.assertEqual(names("src-tauri/src/system_audio/screen_capture.rs"), ["permissions"])
        self.assertEqual(names("src-tauri/src/system_audio/loopback.rs"), [])  # Windows
        self.assertEqual(names("src-tauri/entitlements.plist"), ["permissions"])
        self.assertEqual(names(identity_changed=True), ["permissions", "dictation"])

    def test_microphone(self):
        for path in ("src-tauri/src/mic.rs", "src-tauri/src/mic/macos.rs"):
            self.assertEqual(names(path), ["permissions", "real-microphone", "dictation"])
        self.assertEqual(names(packages=frozenset({"cpal"})), ["permissions", "real-microphone", "dictation"])

    def test_summary_and_speed(self):
        self.assertEqual(names("crates/mojiroku-llm/src/main.rs"), ["metal-summary"])
        self.assertEqual(names(packages=frozenset({"llama-cpp-sys-2"})), ["metal-summary"])
        self.assertEqual(names("vendor/whisper-rs-sys/build.rs"), ["speed", "dictation"])
        self.assertEqual(names(packages=frozenset({"whisper-rs"})), ["speed", "dictation"])
        self.assertEqual(names("crates/mojiroku-core/src/stt/mod.rs"), ["speed", "dictation"])

    def test_dictation(self):
        self.assertEqual(names("src-tauri/src/dictation/paste.rs"), ["dictation"])
        self.assertEqual(names("frontend/src/features/settings/components/Dictation.tsx"), ["dictation"])
        self.assertEqual(names("frontend/src/features/settings/dictationKeys.ts"), ["dictation"])
        self.assertEqual(names("frontend/src/features/dictation/DictationView.tsx"), ["dictation"])
        self.assertEqual(names("crates/mojiroku-core/src/dictation.rs"), ["dictation"])
        self.assertEqual(names("crates/mojiroku-core/src/dictation/history.rs"), ["dictation"])
        self.assertEqual(names("src-tauri/src/settings.rs"), ["dictation"])
        self.assertEqual(names(packages=frozenset({"tauri-plugin-global-shortcut"})), ["dictation"])
        self.assertEqual(names(packages=frozenset({"objc2-app-kit"})), ["dictation"])

    def test_bundle_id_needs_the_data_move(self):
        self.assertEqual(names("crates/mojiroku-core/src/app_data.rs"), ["data-move"])

    def test_keychain_crates_need_the_data_move(self):
        self.assertEqual(names(packages=frozenset({"keyring"})), ["data-move"])


class LockTest(unittest.TestCase):
    def test_version_change(self):
        self.assertEqual(changed_packages(LOCK, LOCK.replace("0.15.3", "0.16.0")), {"cpal"})
        self.assertEqual(changed_packages(LOCK, LOCK), set())

    def test_added_package(self):
        self.assertEqual(changed_packages(LOCK, LOCK + '\n[[package]]\nname = "whisper-rs"\nversion = "1"\n'),
                         {"whisper-rs"})


class IdentityTest(unittest.TestCase):
    def test_version_bump_is_not_identity(self):
        old = '{"version": "0.8.0", "identifier": "a", "bundle": {"macOS": {"x": 1}}}'
        self.assertEqual(identity(old), identity(old.replace("0.8.0", "0.9.0")))
        self.assertNotEqual(identity(old), identity(old.replace('"a"', '"b"')))


class ReportTest(unittest.TestCase):
    def report(self, result):
        with mock.patch.object(release_checks, "git", side_effect=lambda *a: "abc\n" if a[0] == "merge-base" else ""):
            return release_checks.report("origin/main", "HEAD", result)

    def test_can_ship_only_after_app_e2e_passed(self):
        self.assertIn("can ship", self.report("success"))
        for result in ("failure", "cancelled", "skipped", None):
            self.assertNotIn("can ship", self.report(result))
        self.assertIn("app-e2e did not pass (cancelled)", self.report("cancelled"))


if __name__ == "__main__":
    unittest.main()
