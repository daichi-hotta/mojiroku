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
