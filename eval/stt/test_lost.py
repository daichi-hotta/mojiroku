import unittest

from lost import LOST, SENTENCES, closest, groups
from metrics import tokens


class LostSentenceTests(unittest.TestCase):
    def test_a_misheard_sentence_is_not_lost_but_a_missing_one_is(self):
        text = tokens("The ship left. The queen met her minister in May. It rained.", "en")
        misheard = tokens("The queen met the minister in May.", "en")
        missing = tokens("Nobody knows how old the desert is.", "en")
        self.assertEqual(closest(misheard, text), 1 / 7)
        self.assertGreater(closest(missing, text), LOST)
        self.assertEqual(closest(missing, []), 1)

    def test_every_sentence_is_joined_once_and_only_in_full_groups(self):
        records = [dict(language=language, sentence_id=str(i // 2), reference=str(i))
                   for i in range(5 * SENTENCES) for language in ("ja", "en")]
        found = groups(records, "en")
        self.assertEqual([len(group) for group in found], [SENTENCES] * 2)
        self.assertEqual([r["reference"] for r in found[1][:2]], ["40", "42"])
        self.assertEqual({r["language"] for group in found for r in group}, {"en"})


if __name__ == "__main__":
    unittest.main()
