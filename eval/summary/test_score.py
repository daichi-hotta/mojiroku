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
        self.assertEqual(score.score("話者1: 三万円", "- 3 万円（担当: 話者 1）")["findings"], [])
        self.assertEqual(score.numbers(score.normalise("１，２００円")), [("1200", "1200")])
        self.assertEqual(score.score("12.50ドル、十.5倍、1万.5", "- 12.5ドル、十.5倍")["findings"], [])

    def test_bullet_times_and_leading_decimals(self):
        summary = "- **00:11** 予算\n- [00:11] 予算\n1. 00:11: 予算\n12.5万円で合意"
        self.assertEqual(score.score("00:11 話者1: 12.5万円", summary)["findings"], [])


class TimeTests(unittest.TestCase):
    TRANSCRIPT = "00:11 話者1: 予算\n00:27 話者2: 広告\n00:40 話者1: 合意"

    def test_ranges_are_read_as_times_not_numbers(self):
        for sep in ("〜", "~", "-", "–", " 〜 ", " - ", " – "):
            with self.subTest(sep):
                result = score.score(self.TRANSCRIPT, f"- 00:11{sep}00:40 予算")
                self.assertEqual(result["findings"], [])
                self.assertEqual(result["checked"], 2)

    def test_times_are_compared_by_value(self):
        self.assertEqual(score.score(self.TRANSCRIPT, "- 予算は0:27から")["findings"], [])

    def test_a_time_that_is_not_in_the_transcript_is_reported(self):
        result = score.score(self.TRANSCRIPT, "- 00:30 予算\n- 00:15〜00:40 広告")
        self.assertEqual(result["findings"], [{"line": 1, "kind": "time", "text": "00:30"},
                                              {"line": 2, "kind": "time", "text": "00:15"}])

    def test_a_time_spoken_in_the_transcript_is_supported(self):
        transcript = "00:05 話者1: 会議は14:00からです"
        self.assertEqual(score.score(transcript, "- 14:00から会議")["findings"], [])

    def test_a_range_end_is_not_looked_up(self):
        result = score.score(self.TRANSCRIPT, "- 00:40〜01:30 合意")
        self.assertEqual(result["findings"], [])
        self.assertEqual(result["checked"], 2)

    def test_a_range_end_not_later_than_its_start_is_reported(self):
        for end in ("00:11", "00:27"):
            with self.subTest(end):
                result = score.score(self.TRANSCRIPT, f"- 00:27〜{end} 広告")
                self.assertEqual(result["findings"], [{"line": 1, "kind": "time", "text": end}])


class SpeakerTests(unittest.TestCase):
    TRANSCRIPT = "00:00 話者1: 始めます\n00:05 話者2: 見積もりを出します"

    def test_an_invented_speaker_label_is_reported_as_a_name(self):
        result = score.score(self.TRANSCRIPT, "- 見積もり（担当: 話者3）\n- 担当: Speaker 4")
        self.assertEqual(result["findings"], [{"line": 1, "kind": "name", "text": "話者3"},
                                              {"line": 2, "kind": "name", "text": "Speaker 4"}])

    def test_a_capital_that_only_starts_an_item_is_no_name(self):
        def found(summary):
            return [f["text"] for f in score.score("00:05 Speaker 1: Let's ship it.", summary)["findings"]]
        self.assertEqual(found("- Defer it\n- 00:05 Shipping\n**Agreed** on shipping"), [])
        self.assertEqual(found("- Sam: ship it\n- **Kim**: ship it\n- Ship it with Leo"), ["Sam", "Kim", "Leo"])
        self.assertEqual(found("- Bob writes it\n- Kim (Speaker 1) ships it\n- Leo will ship it\n- **Ann** and Leo"),
                         ["Bob", "Kim", "Leo", "Ann", "Leo"])

    def test_the_words_for_an_empty_section_are_no_names(self):
        for nothing in ("None", "No decisions", "- No to-dos"):
            self.assertEqual(score.score("00:00 Speaker 1: Hello", nothing)["findings"], [])

    def test_labels_in_the_transcript_are_never_reported(self):
        result = score.score(self.TRANSCRIPT, "- 見積もり（担当: 話者2）\n- 話者1が進行")
        self.assertEqual(result["findings"], [])
        self.assertEqual(result["checked"], 2)


if __name__ == "__main__":
    unittest.main()
