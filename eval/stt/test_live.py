import argparse
import json
from pathlib import Path
import random
import tempfile
import unittest

import live
from mixed import read_float_wav, write_float_wav

CLIP = [0.0] * 1600 + ([0.1] * 20 + [-0.1] * 20) * 400


def shown(ms, *lines):
    return {"ms": ms, "lines": [
        {"id": i, "text": text, "committed": committed, **({"track": track, "start_ms": start} if track else {})}
        for i, text, committed, track, start in lines]}


SAID = {"language": "en", "said": [
    {"side": "system", "start": 1.0, "end": 3.0, "text": "shall we start"},
    {"side": "mic", "start": 2.0, "end": 4.0, "text": "one moment please"},
]}


class Live(unittest.TestCase):
    def test_a_side_never_talks_over_itself(self):
        lengths = [4.0, 1.0, 6.0, 2.0] * 10
        ends = dict.fromkeys(live.SIDES, 0.0)
        starts = []
        for (side, start), length in zip(live.turns(lengths, random.Random(1)), lengths):
            self.assertGreater(start, ends[side])
            ends[side] = start + length
            starts.append((start, start + length))
        self.assertTrue(any(b[0] < a[1] for a, b in zip(starts, starts[1:])), "the sides never overlap")

    def test_the_microphone_hears_the_other_side_only_with_a_leak(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            write_float_wav(folder / "clip.wav", live.array("f", CLIP).tobytes())
            # The second recording of a sentence is left out.
            records = [{"language": "en", "audio": "clip.wav", "sentence_id": str(i // 2), "reference": f"hello {i}"}
                       for i in range(8)]
            (folder / "manifest.json").write_text(json.dumps({"records": records}))
            quiet = {}
            for leak in (None, -20.0):
                output = folder / str(leak)
                live.build(argparse.Namespace(
                    language="en", output=output, manifest=folder / "manifest.json", turns=4, seed=1, leak=leak))
                said = json.loads((output / "said.json").read_text())["said"]
                self.assertEqual({s["text"] for s in said}, {"hello 0", "hello 2", "hello 4", "hello 6"})
                mic = live.array("f", read_float_wav(output / "mic.wav"))
                own = [s for s in said if s["side"] == "mic"]
                other = next(s for s in said if s["side"] == "system"
                             and all(o["end"] < s["start"] or o["start"] > s["end"] for o in own))
                part = mic[int(other["start"] * live.RATE) + 800:int(other["end"] * live.RATE)]
                quiet[leak] = (sum(x * x for x in part) / len(part)) ** 0.5
            self.assertLess(quiet[None], 0.001)
            self.assertGreater(quiet[-20.0], 0.003)

    def test_each_side_is_compared_with_its_own_words(self):
        run = [shown(4000, (2, "Shall we start?", True, "system", 1000)),
               shown(6000, (2, "Shall we start?", True, "system", 1000), (3, "One moment please.", False, "mic", 2000))]
        r = live.result(SAID, run)
        self.assertEqual((r["error_rate"], r["lost"], r["clips"], r["appeared"]), (0, 0, 2, 1))
        self.assertAlmostEqual(r["wait"][2], 6 - (2 + 2 / 3))
        # The words of the others on the right are errors, although the text is right.
        run[1]["lines"].append({"id": 5, "text": "shall we start", "committed": True, "track": "mic", "start_ms": 900})
        self.assertEqual(live.result(SAID, run)["sides"], {"mic": 1, "system": 0})

    def test_captions_without_a_track_are_one_text(self):
        r = live.result(SAID, [shown(5000, (0, "Shall we start?", True, None, 0))])
        self.assertEqual((r["sides"], r["lost"]), ({"both": 0.5}, 1))

    def test_the_wait_of_overlapping_turns_belongs_to_the_right_words(self):
        # The turn that began first is still running, so its last words come after the other turn's.
        spoken = [("a", 1.0), ("b", 10.0), ("c", 2.0), ("d", 3.0)]
        self.assertEqual(live.waits(spoken, [(4.0, ["a", "c", "d"])]), [3.0, 2.0, 1.0])
        # A word that appears later has its own wait, and none is negative.
        later = [(4.0, ["a", "c", "d"]), (12.0, ["a", "b", "c", "d"])]
        self.assertEqual(sorted(live.waits(spoken, later)), [1.0, 2.0, 2.0, 3.0])

    def test_lines_that_left_the_screen_still_count(self):
        run = [shown(4000, (2, "Shall we start?", True, "system", 1000), (3, "One", False, "mic", 2000)),
               shown(6000, (3, "One moment please.", True, "mic", 2000))]
        self.assertEqual(live.result(SAID, run)["error_rate"], 0)

    def test_a_run_without_captions_is_still_scored(self):
        for run in ([], [shown(1000)], [shown(4000, (2, "Something else", True, "system", 1000))]):
            r = live.result(SAID, run)
            self.assertEqual((r["error_rate"] >= 1, r["lost"], r["appeared"], r["wait"]), (True, 2, 0, None))

    def test_only_the_final_text_of_a_caption_needs_a_translation(self):
        run = {"snapshots": [shown(4000, (2, "Shall we", False, "system", 1000)),
                             shown(6000, (2, "Shall we start?", True, "system", 1000), (3, "Yes.", True, "mic", 2000))],
               "translations": [{"id": 2, "text": "Shall we", "ms": 900}, {"id": 2, "text": "Shall we start?", "ms": 1500},
                                {"id": 3, "text": "Yes.", "ms": None}]}
        self.assertEqual(live.translated(run), ([1.5], 2))
        turns = [{"lines": 1, "ms": 3000, "failed": False}, {"lines": 2, "ms": 1000, "failed": True}]
        self.assertEqual(live.translation_score({**run, "turns": turns}),
                         "1 of 2 captions, after 1.5 s (90% within 1.5 s), 2 turns of 2.0 s on average, 3.0 s at most, 1 failed")
        self.assertEqual(live.translation_score({**run, "translations": [], "turns": []}), "0 of 2 captions, 0 turns, 0 failed")
        before = {"snapshots": [], "translations": [{"id": 2, "ms": 900, "done": True}], "skipped": 0}
        self.assertIn("not scored", live.translation_score(before))


if __name__ == "__main__":
    unittest.main()
