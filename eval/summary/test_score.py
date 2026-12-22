import json
from pathlib import Path
import unittest

import score

CASES = sorted(p for p in (Path(__file__).parent / "cases").iterdir() if p.is_dir())


def run(case, summary):
    return score.score((case / "transcript.txt").read_text(encoding="utf-8"),
                       (case / summary).read_text(encoding="utf-8"))


class CaseTests(unittest.TestCase):
    def test_there_are_two_cases_per_language(self):
        self.assertGreaterEqual(sum(c.name.startswith("ja-") for c in CASES), 2)
        self.assertGreaterEqual(sum(c.name.startswith("en-") for c in CASES), 2)

    def test_faithful_summaries_have_no_findings(self):
        for case in CASES:
            with self.subTest(case.name):
                result = run(case, "faithful.md")
                self.assertEqual(result["findings"], [])
                self.assertGreater(result["checked"], 0)

    def test_every_planted_error_is_found(self):
        for case in CASES:
            with self.subTest(case.name):
                result = run(case, "planted.md")
                expected = json.loads((case / "expected.json").read_text(encoding="utf-8"))
                found = [[f["line"], f["kind"], f["text"]] for f in result["findings"]]
                self.assertEqual(sorted(found), sorted(expected))
                self.assertEqual(result["unsupported"], len(expected))


class NumberTests(unittest.TestCase):
    def test_kanji_and_mixed_numerals(self):
        cases = {"三万": "30000", "3万": "30000", "1万2000": "12000", "百二十万": "1200000",
                 "九十六万": "960000", "二億五千万": "250000000", "二〇二六": "2026", "0.4": "0.4"}
        for token, value in cases.items():
            self.assertEqual(score.to_number(token), value, token)

    def test_words_that_only_look_numeric_are_skipped(self):
        self.assertIsNone(score.to_number("一"))
        self.assertIsNone(score.to_number("万"))

    def test_full_width_and_separators(self):
        self.assertEqual(score.numbers(score.normalise("１，２００円")), [("1200", "1200")])


if __name__ == "__main__":
    unittest.main()
