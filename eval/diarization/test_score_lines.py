import unittest

from score_lines import score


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


if __name__ == "__main__":
    unittest.main()
