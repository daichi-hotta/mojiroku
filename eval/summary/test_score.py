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
                 "九十六万": "960000", "二億五千万": "250000000", "二〇二六": "2026", "0.4": "0.4",
                 "十": "10", "百万": "1000000", "千": "1000", "1.2万": "12000", "1.2億": "120000000"}
        for token, value in cases.items():
            self.assertEqual(score.to_number(token), value, token)

    def test_lone_one_is_skipped_in_summaries_but_supports_1_in_transcripts(self):
        self.assertIsNone(score.to_number("万"))
        self.assertEqual(score.score("一時間話した", "- 1時間、一緒に")["findings"], [])
        self.assertEqual(len(score.score("1.2億人", "- 1.2万人")["findings"]), 1)

    def test_full_width_and_separators(self):
        self.assertEqual(score.numbers(score.normalise("１，２００円")), [("1200", "1200")])
        self.assertEqual(score.score("12.50ドル、十.5倍、1万.5", "- 12.5ドル、十.5倍")["findings"], [])

    def test_bullet_times_and_leading_decimals(self):
        summary = "- **00:11** 予算\n- [00:11] 予算\n1. 00:11: 予算\n12.5万円で合意"
        self.assertEqual(score.score("00:11 話者1: 12.5万円", summary)["findings"], [])


if __name__ == "__main__":
    unittest.main()
