from collections import Counter
import json
from pathlib import Path
import re
import subprocess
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
            "missing decision": ["the 25th"], "not decided": ["the 18th"], "missing to-do": ["draft"],
            "owner nobody named": [], "made up": []})

    def test_a_meeting_with_nothing_to_list(self):
        expected = {"decisions": {}, "not_decided": {}, "todos": {}, "nothing": ["decisions", "todos"]}
        parsed = {"decisions": ["Use a cache"], "todos": [todo("Meet for lunch")]}
        self.assertEqual(run.check_minutes(expected, parsed)["made up"], ["Use a cache", "Meet for lunch"])
        owned = {"decisions": [], "todos": [{"text": "Have a key made", "assignee": "Yui Tanaka", "due": None}]}
        self.assertEqual(run.check_minutes({**expected, "no_owner": True}, owned)["owner nobody named"], ["Yui Tanaka"])
        self.assertEqual(run.check_minutes(expected, {"decisions": [], "todos": []})["made up"], [])

    def test_a_speaker_in_the_text_is_not_the_owner(self):
        for line, owner in (("- 話者3に確認してもらう（担当: 話者1、期限: 16日）", "話者1"), ("- Write it (Owner: Sam, due: Friday)", "Sam"),
                            ("- 鈴木: 下書きを出す（13日）", None)):
            self.assertEqual(run.owner_in(line), owner)
        self.assertEqual(run.missing_todos(EXPECTED, [("鈴木に下書きをもらう 田中 13日", "田中")]), ["draft"])
        self.assertEqual(run.missing_todos(EXPECTED, [("- 鈴木: 下書きを出す（13日）", None)]), [])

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

    def test_a_line_is_translated_with_the_three_before_it(self):
        lines = run.with_context([(str(i), text) for i, text in enumerate("abcdaef")])
        self.assertEqual([at for at, _ in lines], list("0123456"))
        self.assertEqual(lines[3][1], {"text": "d", "before": ["a", "b", "c"]})
        self.assertEqual(lines[1][1]["before"], ["a"])
        # A text that comes twice has one translation in the app.
        self.assertEqual([lines[0][1]["before"], lines[4][1]["before"]], [[], []])

    def test_the_quick_run_is_minutes_marked_questions_and_translation(self):
        def kinds(quick):
            return Counter(step[2] for step in run.plan([Path("m.gguf")], MEETINGS, [CASE], quick=quick))
        self.assertEqual(kinds(True), {"minutes": 2, "answer": 6, "translation": 2})
        count, questions = len(MEETINGS) + 1, sum(len(run.read(m)[2]["questions"]) for m in MEETINGS)
        self.assertEqual(kinds(False), {"minutes": count, "summary": count, "action_items": count,
                                        "answer": questions, "translation": 2})

    def test_the_comparison_with_names(self):
        steps = [(m.name, kind) for _, m, kind, *_ in run.plan([Path("m.gguf")], MEETINGS, [CASE], names=True)]
        self.assertEqual(steps[:2], [("en-help-center", "minutes"), ("en-help-center", "minutes with names")])
        self.assertEqual(len(steps), 12)
        named = run.with_names({"todos": {"book": ["ホール", "話者2"]}}, {"2": "田中 美咲"})
        self.assertEqual(named["todos"], {"book": ["ホール", "(?i:田中|美咲)"]})
        self.assertEqual(run.missing_todos(named, [("ホールの予約", "話者2")]), ["book"])

    def test_a_step_that_fails_is_a_problem_and_the_next_one_runs(self):
        class Fake:
            calls = 0

            def app(self, command, *_, stdin=None):
                return json.dumps({"text": "- 担当: ○○", "decisions": [], "todos": []}) if command == "minutes" else ""

            def model(self, *_):
                self.calls += 1
                if self.calls == 1:
                    raise subprocess.TimeoutExpired("mojiroku-llm", 900)
                return ""
        steps = [(Path("m.gguf"), CASE, "minutes", run.run_template, ("minutes", False))] * 2
        first, second = run.evaluate(Fake(), steps)
        self.assertIn("TimeoutExpired", first["problems"][0])
        self.assertEqual(second["problems"], ["copied from the prompt: ○○"])

    def test_the_action_items_must_name_the_right_owner(self):
        class Fake:
            text = ""

            def app(self, command, *_, stdin=None):
                return json.dumps({"text": self.text}) if command == "minutes" else ""

            def model(self, *_):
                return ""
        fake, meeting = Fake(), run.HERE / "meetings" / "en-help-center"
        def missing():
            return [p for p in run.run_template(fake, None, meeting, "action_items", True)[1] if "to-do" in p]
        fake.text = ("- Set up redirects (owner: Leo, due: May 6)\n- Rewrite ten articles (owner: Maya, due: April 30)\n"
                     "- Write the email (owner: Speaker 1)")
        self.assertEqual(missing(), [])
        fake.text = fake.text.replace("Leo", "Maya")
        self.assertEqual(len(missing()), 1)

    def test_no_meeting_has_the_words_of_the_example_in_the_prompt(self):
        for folder in [*MEETINGS, *(run.HERE / "cases").iterdir()]:
            self.assertIsNone(run.EXAMPLE.search((folder / "transcript.txt").read_text(encoding="utf-8")), folder.name)
        prompts = (run.HERE.parents[1] / "crates/mojiroku-core/src/summarize/mod.rs").read_text(encoding="utf-8")
        self.assertIn("パンフレットを印刷する（担当: ○○、期限: ○月○日）", prompts)
        self.assertIn("Print the brochures (owner: NAME, due: DATE)", prompts)

    def test_table_counts_runs_and_problems(self):
        rows = run.table([{"model": "m", "kind": "answer", "problems": p} for p in ([], ["a", "b"])])
        self.assertIn("| m | answer | 2 | 1 | 2 |", rows)


if __name__ == "__main__":
    unittest.main()
