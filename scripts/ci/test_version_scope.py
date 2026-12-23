import unittest
from pathlib import Path
from unittest.mock import patch

from app_e2e_scope import VERSION_LINES, decide, version_only


class VersionScopeTest(unittest.TestCase):
    def test_only_app_versions(self):
        root = Path(__file__).resolve().parents[2]
        before = {p: (root / p).read_bytes() for p in VERSION_LINES}
        after = {}
        for p, numbers in VERSION_LINES.items():
            lines = before[p].splitlines(keepends=True)
            for n in numbers or (lines.index(b'name = "mojiroku"\n') + 2,):
                fields = lines[n - 1].split(b'"')
                fields[-2] = b"987.6.5"
                lines[n - 1] = b'"'.join(fields)
            after[p] = b"".join(lines)
        self.assertTrue(version_only(before, after))
        for p in after:
            self.assertFalse(version_only(before, {**after, p: after[p] + b"extra"}))
            self.assertFalse(version_only(before, {**after, p: before[p]}))

    @patch("app_e2e_scope.release_diff", return_value=True)
    def test_requires_complete_set(self, diff):
        paths = list(VERSION_LINES) + ["docs/release-notes/v1.md"]
        self.assertEqual(decide("pull_request", paths)[0], "build")
        self.assertEqual(decide("pull_request", paths[1:])[0], "full")
        self.assertEqual(decide("pull_request", paths + ["src/lib.rs"])[0], "full")
        self.assertEqual(decide("push", paths)[0], "full")
