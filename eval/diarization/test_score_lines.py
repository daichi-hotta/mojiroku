import unittest

from score_lines import score, speaking_times


class ScoreLines(unittest.TestCase):
    def test_labels_are_paired_with_people_before_counting(self):
        reference = [[0, 10, "A"], [10, 20, "B"], [20, 30, "A"]]
        lines = [[0, 5], [5, 10], [11, 19], [21, 29], [40, 50]]
        turns = [(0, 10, "S2"), (10, 19, "S1"), (21, 25, "S3")]
        # The line at 40 s has no speaker in the reference and does not count.
        self.assertEqual(score(reference, lines, turns), {"right": 3, "wrong": 1, "none": 0})

    def test_a_line_without_a_turn_has_no_speaker(self):
        self.assertEqual(score([[0, 10, "A"], [10, 20, "B"]], [[0, 5], [12, 18]], [(0, 10, "S1")]),
                         {"right": 1, "wrong": 0, "none": 1})
        self.assertEqual(score([[0, 10, "A"]], [[0, 5]], []), {"right": 0, "wrong": 0, "none": 1})

    def test_equal_turns_always_favor_the_first_in_milliseconds(self):
        for start in (0, 10, 100):
            turns = [(start, start + .2, "S1"), (start + .2, start + .4, "S2")]
            times = speaking_times((start, start + 1), turns)
            self.assertEqual(times.most_common(1), [("S1", .2)])

    def test_breakdown_keeps_one_pairing_for_the_whole_recording(self):
        reference = [(0, 4, "A"), (4, 8, "B"), (8, 10, "C"), (10, 11, "A")]
        lines = [(0, 2), (2, 4), (4, 6), (6, 8), (8, 9), (9.5, 10.25), (10.5, 11), (11, 12)]
        turns = [(0, 4, "S2"), (4, 8, "S1"), (8, 9, "S3"), (9.5, 10, "S1")]
        result = score(reference, lines, turns, breakdown=True)
        groups = result.pop("breakdown")
        self.assertEqual(result, score(reference, lines, turns))
        self.assertEqual(result, {"right": 5, "wrong": 1, "none": 1})
        self.assertEqual(groups["under_1s"], {"right": 0, "wrong": 1, "none": 1})
        self.assertEqual(groups["multiple_people"], {"right": 0, "wrong": 1, "none": 0})
        for a, b in [("under_1s", "at_least_1s"), ("one_person", "multiple_people")]:
            for key in result:
                self.assertEqual(groups[a][key] + groups[b][key], result[key])

    def test_all_turns_of_a_speaker_count_together(self):
        reference = [[0, 34, "A"], [40, 50, "B"]]
        turns = [(0, 10, "S1"), (10, 24, "S2"), (24, 34, "S1"), (40, 50, "S2")]
        self.assertEqual(score(reference, [[0, 34], [40, 50]], turns), {"right": 2, "wrong": 0, "none": 0})

    def test_a_turn_that_only_touches_the_line_does_not_count(self):
        self.assertEqual(speaking_times((1, 2), [(0, 1.45, "S1"), (1.5, 1.9, "S2")]).keys(), {"S2"})
        turns = [(0, 1.45, "S1"), (1.5, 1.8, "S2"), (1.85, 6, "S1")]
        self.assertEqual(speaking_times((1, 2.3), turns).most_common(1)[0][0], "S1")
        self.assertEqual(speaking_times((1, 1.4), [(0, 1.3, "S1")]).keys(), {"S1"})
        self.assertEqual(speaking_times((1, 1.9), [(0, 1.44, "S1"), (1.45, 1.7, "S2")]).most_common(1)[0][0], "S1")
        turns = [(0, 1.49, "S1"), (1.6, 1.7, "S2")]
        self.assertEqual(speaking_times((1, 2.5), turns).most_common(1)[0][0], "S1")


if __name__ == "__main__":
    unittest.main()
