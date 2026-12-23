from collections import Counter
import json
from pathlib import Path
import re
import unittest

import run

MEETINGS = sorted(p for p in (run.HERE / "meetings").iterdir() if p.is_dir())
CASE = run.HERE / "cases" / "en-launch"
EXPECTED = {"decisions": {"the 25th": "25日"}, "not_decided": {"the 18th": "18日に"},
            "todos": {"draft": ["下書き", "鈴木|話者3", "13日"]}}


def todo(text, assignee=None, due=None):
    return {"text": text, "assignee": assignee, "due": due}


class MeetingTests(unittest.TestCase):
    def test_every_expected_time_is_a_line_and_every_pattern_compiles(self):
        for folder in MEETINGS:
            with self.subTest(folder.name):
                times = {line.split()[0] for line in (folder / "transcript.txt").read_text(encoding="utf-8").splitlines()}
                expected = json.loads((folder / "expected.json").read_text(encoding="utf-8"))
                asked = [q for q in expected["questions"] if q.get("found", True)]
                self.assertLessEqual({t for q in asked for t in q["source"]} | set(expected.get("translation", {})), times)
                for pattern in [*expected["decisions"].values(), *expected["not_decided"].values(),
                                *expected.get("translation", {}).values(), *(p for q in asked for p in q["answer"]),
                                *(p for ps in expected["todos"].values() for p in ps)]:
                    re.compile(pattern)
                self.assertGreater(len(expected["questions"]), len(asked))  # one the meeting cannot answer


class CheckTests(unittest.TestCase):
    def test_right_minutes_have_no_problem(self):
        parsed = {"decisions": ["2月25日に開催"], "todos": [todo("下書きを出す", "鈴木", "2月13日")]}
        self.assertFalse(any(run.check_minutes(EXPECTED, parsed).values()))

    def test_missing_and_invented_decisions_and_split_todos_are_found(self):
        parsed = {"decisions": ["18日に開催"], "todos": [todo("下書きを出す", "田中", "2月13日"), todo("鈴木が確認")]}
        self.assertEqual(run.check_minutes(EXPECTED, parsed), {
            "missing decision": ["the 25th"], "not decided": ["the 18th"], "missing to-do": ["draft"]})

    def test_an_answer_needs_the_fact_and_the_line(self):
        question = {"ask": "?", "answer": ["25日"], "source": ["00:36"]}
        def check(text, *starts, found=True):
            return run.check_answer(question, {"text": text, "found": found,
                                               "sources": [{"start_ms": s} for s in starts]}, run.clock)
        self.assertEqual(check("2月25日です。", 11_000, 36_000), [])
        self.assertEqual(check("2月18日です。", 11_000), ["lacks 25日", "does not show the right line"])
        self.assertEqual(check("", found=False), ["says that the meeting does not say"])

    def test_a_question_without_an_answer(self):
        question = {"ask": "?", "found": False}
        self.assertEqual(run.check_answer(question, {"sources": []}, run.clock), [])
        self.assertEqual(len(run.check_answer(question, {"sources": [{"start_ms": 0}]}, run.clock)), 1)

    def test_translation(self):
        lines = [{"text": "On the 25th."}, {"text": "はい"}, {"error": "x"}, {"text": "Yes."}]
        problems = run.check_translation({"00:00": "25", "00:03": "No"}, ["00:00", "00:01", "00:02", "00:03"], lines, "en")
        self.assertEqual(list(problems), ["00:01", "00:02", "00:03"])
        self.assertEqual(run.check_translation({}, ["00:00"], [{"text": "Yes."}], "ja"), {"00:00": "not in ja: Yes."})

    def test_the_quick_run_is_minutes_marked_questions_and_translation(self):
        class Fake:
            def app(self, command, *_, stdin=None):
                empty = {"text": "", "decisions": [], "todos": [], "found": False, "sources": []}
                return json.dumps(empty) if command in ("minutes", "answer") else "prompt"

            def model(self, *_):
                return ""

            def translate(self, _model, texts, _target):
                return [{"text": ""} for _ in texts]

        def kinds(quick):
            results = run.evaluate(Fake(), [Path("m.gguf")], MEETINGS[:1], [CASE], quick=quick)
            return Counter(r["kind"] for r in results)
        self.assertEqual(kinds(True), {"minutes": 1, "answer": 3, "translation": 1})
        self.assertEqual(kinds(False), {"minutes": 2, "summary": 2, "action_items": 2, "answer": 10, "translation": 1})

    def test_table_counts_runs_and_problems(self):
        rows = run.table([{"model": "m", "kind": "answer", "problems": p} for p in ([], ["a", "b"])])
        self.assertIn("| m | answer | 2 | 1 | 2 |", rows)


if __name__ == "__main__":
    unittest.main()
