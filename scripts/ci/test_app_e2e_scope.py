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

    def test_merges_into_develop_leave_the_recordings_to_the_signed_build(self):
        for event in ("push", "workflow_dispatch"):
            self.assertEqual(decide(event, [], merged=True)[0], "build")

    def test_mixed_changes_take_the_strongest_check(self):
        ui = "frontend/src/features/history/HistoryView.tsx"
        export = "crates/mojiroku-core/src/export/mod.rs"
        self.assertEqual(self.scope("docs/help.md", ui), "browser")
        self.assertEqual(self.scope("frontend/src/index.css"), "browser")
        self.assertEqual(self.scope(ui, export), "build")
        self.assertEqual(self.scope(export, "frontend/src/App.tsx"), "full")
        self.assertEqual(self.scope(ui, "frontend/src/features/meeting/MeetingView.tsx"), "full")
        self.assertEqual(self.scope(ui, event="schedule"), "full")

    def test_unreadable_diff_is_full(self):
        self.assertEqual(self.scope(), "full")
        self.assertEqual(self.scope("", "  "), "full")

    def test_app_code_build_and_e2e_are_full(self):
        for path in (
            "src-tauri/src/commands/recording.rs",
            "crates/mojiroku-core/src/crosstalk.rs",
            "vendor/whisper-rs-sys/build.rs",
            "frontend/src/i18n/ja.ts",
            "Cargo.lock",
            "package-lock.json",
            "eval/app/run.py",
            "eval/stt/download.py",
            "eval/stt/metrics.py",
            "eval/pipeline/check.py",
            "scripts/ci/app_e2e_scope.py",
            "scripts/build-sidecar.sh",
            ".github/workflows/ci.yml",
            "justfile",
            "LICENSE",
            "NOTICE",
            "a-new-top-level-file",
        ):
            with self.subTest(path=path):
                self.assertEqual(self.scope("docs/a.md", path), "full")

    def test_files_outside_the_app_are_none(self):
        self.assertEqual(self.scope("docs/operations/release-and-update.md", "AGENTS.md"), "none")
        self.assertEqual(self.scope("landing/src/pages/index.astro", ".editorconfig"), "none")
        self.assertEqual(self.scope(".github/workflows/agent.yml", "scripts/agent/gate.py"), "build")
        self.assertEqual(self.scope("eval/diarization/README.md", "eval/diarization/gt.json"), "none")

    def test_japanese_paths_are_matched(self):
        self.assertEqual(self.scope("docs/decisions/ADR-0031_VAD区間の間に無音を挟む.md"), "none")
        self.assertEqual(self.scope("src-tauri/資料.txt"), "full")

    def test_markdown_under_app_paths_is_documentation(self):
        self.assertEqual(self.scope("eval/app/README.md", "crates/mojiroku-mcp/README.md"), "none")

    def test_script_writes_github_output(self):
        script = os.path.join(os.path.dirname(__file__), "app_e2e_scope.py")
        with tempfile.NamedTemporaryFile("r", suffix=".txt") as out:
            env = dict(os.environ, EVENT="pull_request", GITHUB_OUTPUT=out.name)
            result = subprocess.run(
                [sys.executable, script],
                input="docs/a.md\n",
                capture_output=True,
                text=True,
                env=env,
                check=True,
            )
            self.assertIn("App E2E scope: none", result.stdout)
            self.assertEqual(out.read(), "scope=none\n")


class GitOutputTest(unittest.TestCase):
    def test_workflow_diff_prints_japanese_paths_unquoted(self):
        # ci.yml pipes `git -c core.quotePath=false diff --name-only` into the script.
        with tempfile.TemporaryDirectory() as repo:
            def git(*args):
                return subprocess.run(
                    ["git", "-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.com", *args],
                    capture_output=True, text=True, check=True,
                ).stdout
            git("init", "-q")
            git("commit", "-q", "--allow-empty", "-m", "base")
            os.makedirs(os.path.join(repo, "docs"))
            with open(os.path.join(repo, "docs", "決定.md"), "w", encoding="utf-8") as f:
                f.write("x\n")
            git("add", "-A")
            git("commit", "-q", "-m", "doc")
            names = git("-c", "core.quotePath=false", "diff", "--no-renames", "--name-only", "HEAD^1", "HEAD")
            self.assertEqual(names.splitlines(), ["docs/決定.md"])
            self.assertEqual(decide("pull_request", names.splitlines())[0], "none")

    def test_workflow_diff_lists_the_old_side_of_a_rename(self):
        with tempfile.TemporaryDirectory() as repo:
            def git(*args):
                return subprocess.run(
                    ["git", "-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.com", *args],
                    capture_output=True, text=True, check=True,
                ).stdout
            git("init", "-q")
            os.makedirs(os.path.join(repo, "eval", "app"))
            with open(os.path.join(repo, "eval", "app", "run.py"), "w", encoding="utf-8") as f:
                f.write("print('the app E2E')\n" * 20)
            git("add", "-A")
            git("commit", "-q", "-m", "base")
            os.makedirs(os.path.join(repo, "docs"))
            git("mv", "eval/app/run.py", "docs/run.py")
            git("commit", "-q", "-m", "move")
            names = git("-c", "core.quotePath=false", "diff", "--no-renames", "--name-only", "HEAD^1", "HEAD")
            self.assertEqual(sorted(names.splitlines()), ["docs/run.py", "eval/app/run.py"])
            self.assertEqual(decide("pull_request", names.splitlines())[0], "full")


if __name__ == "__main__":
    unittest.main()
