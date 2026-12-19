import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))

from app_e2e_scope import decide  # noqa: E402


class DecideTest(unittest.TestCase):
    def scope(self, *paths: str, event: str = "pull_request") -> str:
        return decide(event, list(paths))[0]

    def test_pushes_and_manual_runs_are_full(self):
        self.assertEqual(self.scope("docs/README.md", event="push"), "full")
        self.assertEqual(self.scope(event="workflow_dispatch"), "full")

    def test_unreadable_diff_is_full(self):
        self.assertEqual(self.scope(), "full")
        self.assertEqual(self.scope("", "  "), "full")

    def test_native_code_and_build_are_full(self):
        for path in (
            "src-tauri/src/commands/recording.rs",
            "crates/mojiroku-core/src/crosstalk.rs",
            "Cargo.lock",
            "package-lock.json",
            "eval/app/run.py",
            "scripts/ci/app_e2e_scope.py",
            ".github/workflows/ci.yml",
        ):
            with self.subTest(path=path):
                self.assertEqual(self.scope("docs/a.md", path), "full")

    def test_frontend_and_other_files_are_mic(self):
        self.assertEqual(self.scope("frontend/src/App.tsx"), "mic")
        self.assertEqual(self.scope("docs/a.md", ".github/workflows/agent.yml"), "mic")
        self.assertEqual(self.scope("frontend/package-lock.json"), "mic")

    def test_documentation_only_is_none(self):
        self.assertEqual(self.scope("docs/operations/release-and-update.md", "AGENTS.md"), "none")
        self.assertEqual(self.scope("landing/src/pages/index.astro", "NOTICE"), "none")

    def test_markdown_under_full_paths_is_documentation(self):
        self.assertEqual(self.scope("eval/app/README.md", "crates/mojiroku-mcp/README.md"), "none")

    def test_script_writes_github_output(self):
        script = os.path.join(os.path.dirname(__file__), "app_e2e_scope.py")
        with tempfile.NamedTemporaryFile("r", suffix=".txt") as out:
            env = dict(os.environ, EVENT="pull_request", GITHUB_OUTPUT=out.name)
            result = subprocess.run(
                [sys.executable, script],
                input="frontend/src/App.tsx\n",
                capture_output=True,
                text=True,
                env=env,
                check=True,
            )
            self.assertIn("App E2E scope: mic", result.stdout)
            self.assertEqual(out.read(), "scope=mic\n")


if __name__ == "__main__":
    unittest.main()
