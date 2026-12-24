from array import array
import json
from pathlib import Path
import random
import unittest

from metrics import tokens
from terms import RATE, choose, count, join, level, quiet, table, voices, written


class TermTests(unittest.TestCase):
    def test_a_term_is_found_without_its_separators_but_only_whole(self):
        # Escapes keep source prose in English; these represent a Japanese name.
        name = "\u30ab\u30dc\u30fb\u30c0\u30fb\u30ed\u30ab"
        self.assertTrue(written(name, "\u30ab\u30dc\u30c0\u30ed\u30ab\u306b", "ja"))
        self.assertFalse(written(name, "\u30ab\u30dc\u30c0\u30ed", "ja"))
        self.assertTrue(written("Xi'an", "the palace at Xi\u2019an.", "en"))
        self.assertTrue(written("boda-boda", "Boda boda taxis", "en"))
        self.assertFalse(written("Ed Davey", "Fred Davey", "en"))

    def test_terms_are_counted_as_right_or_as_never_said(self):
        self.assertEqual(
            count("Ed Davey met Liggins.", "Ed Davey met Huhne.", ["Ed Davey", "Liggins", "Huhne", "Goma"], "en"),
            {"spoken": ["Ed Davey", "Liggins"], "right": ["Ed Davey"], "false": ["Huhne"], "full_stops": 1})

    def test_one_recording_per_sentence_with_terms_of_one_list(self):
        records = [dict(language=language, sentence_id=sentence, reference=reference)
                   for language, sentence, reference in (
                       ("en", "1", "Goma is a city"), ("en", "1", "Goma is a city"),
                       ("en", "2", "from Goma to Sintra"), ("en", "3", "Sintra is a town"),
                       ("en", "4", "no name here"), ("ja", "5", "Goma"))]
        chosen = choose(records, [["Goma"], ["Sintra"]], "en")
        self.assertEqual([[record["sentence_id"] for record in group] for group in chosen], [["1"], ["3"]])

    def test_the_lists_hold_different_terms(self):
        lists = json.loads(Path(__file__).with_name("terms.json").read_text(encoding="utf-8"))
        for language, (first, second) in lists.items():
            every = ["".join(tokens(term, language)) for term in first + second]
            self.assertEqual(len(every), len(set(every)))

    def test_clips_are_joined_at_one_loudness_with_pauses(self):
        loud, low = array("f", [0.5, -0.5] * 100), array("f", [0.001, -0.001] * 100)
        joined = join([loud, low])
        pause = int(RATE * 0.8)
        self.assertEqual(len(joined), 2 * (200 + pause))
        self.assertAlmostEqual(level(joined[:200]), 0.07, places=5)
        self.assertAlmostEqual(level(joined[200 + pause:400 + pause]), 0.07, places=5)
        self.assertEqual(set(joined[200:200 + pause]), {0.0})

    def test_made_worse_audio_has_the_stated_levels(self):
        speech = array("f", [0.25, -0.25] * 4000)
        low = quiet(speech, random.Random(1))
        # Noise at a tenth of the power adds 5% to the level.
        self.assertAlmostEqual(level(low) / 0.0025, 1.05, delta=0.02)
        mixed = voices(speech, [array("f", [0.1, 0.1, -0.1, -0.1])])
        self.assertEqual(len(mixed), len(speech))
        # Voices at 1.78 times the speech. The two never line up here, so their powers add up.
        self.assertAlmostEqual(level(mixed) / 0.25, (1 + 1.778 ** 2) ** 0.5, delta=0.01)
        loud = voices(array("f", [0.9, -0.9] * 10), [array("f", [0.1, 0.1, -0.1, -0.1])])
        self.assertAlmostEqual(max(loud), 1.0, places=5)

    def test_table_adds_up_the_recordings(self):
        rows = [dict(variant=variant, spoken=["a", "b"], right=right, false=false, errors=1,
                     reference_units=10, full_stops=2)
                for variant in ("none", "own", "other")
                for right, false in ((["a"], []), (["a", "b"], ["c"]))]
        self.assertEqual(table(rows).splitlines()[3],
                         "| The list with the spoken terms | 3 of 4 | 1 | 10.0% | 4 |")


if __name__ == "__main__":
    unittest.main()
