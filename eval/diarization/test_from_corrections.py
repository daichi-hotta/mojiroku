import contextlib
import io
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from from_corrections import REPO, main

# (idx, start_ms, end_ms, speaker_id now, correction row as (predicted, corrected) or None)
LINES = [
    (0, 0, 10000, 'S1', None),               # never touched: right
    (1, 10000, 14000, 'S2', ('S1', 'S2')),   # wrong speaker: 4 s
    (2, 14000, 16000, 'S1', (None, 'S1')),   # had no speaker: 2 s unassigned
    (3, 16000, 20000, 'S2', ('S2', 'S2')),   # confirmed: right
    (4, 20000, 25000, None, ('S1', None)),   # removed the speaker: 5 s, not in the total
    (5, 25000, 30000, None, None),           # no speaker at all: not in the total
]


def make_db(path, version=11, lines=LINES):
    conn = sqlite3.connect(path)
    conn.executescript(
        'CREATE TABLE segments (id INTEGER PRIMARY KEY, recording_id TEXT, idx INTEGER,'
        ' start_ms INTEGER, end_ms INTEGER, text TEXT, speaker_id TEXT);'
        'CREATE TABLE speaker_corrections (recording_id TEXT, idx INTEGER, predicted TEXT,'
        ' corrected TEXT, corrected_at TEXT);')
    for idx, start, end, speaker, correction in lines:
        conn.execute('INSERT INTO segments (recording_id, idx, start_ms, end_ms, text, speaker_id)'
                     ' VALUES (?, ?, ?, ?, ?, ?)', ('r1', idx, start, end, 'secret words', speaker))
        if correction:
            conn.execute('INSERT INTO speaker_corrections VALUES (?, ?, ?, ?, ?)',
                         ('r1', idx, *correction, 'now'))
    conn.execute(f'PRAGMA user_version={version}')
    conn.commit()
    conn.close()


def run(*argv):
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        result = main(list(argv))
    return result, stdout.getvalue()


class FromCorrectionsTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.db = self.root / 'mojiroku.db'

    def tearDown(self):
        self.temp.cleanup()

    def test_counts_wrong_and_unassigned_time(self):
        make_db(self.db)
        result, out = run('--db', str(self.db), '--recording', 'r1')
        self.assertEqual(result['lines'], 6)
        self.assertEqual(result['corrected'], 4)
        self.assertEqual(result['speech_s'], 20.0)
        self.assertEqual(result['wrong_s'], 4.0)
        self.assertEqual(result['unassigned_s'], 2.0)
        self.assertEqual(result['removed_s'], 5.0)
        self.assertIn('wrong speaker: 4.0 s (20.0%)', out)
        self.assertIn('unassigned: 2.0 s (10.0%)', out)
        self.assertIn('removed speaker: 5.0 s (25.0%)', out)
        self.assertNotIn('secret', out)

    def test_self_lines_are_left_out(self):
        make_db(self.db, lines=[
            (0, 0, 10000, 'S1', None),
            (1, 10000, 20000, 'self', None),            # mic track, untouched
            (2, 20000, 23000, 'S1', ('self', 'S1')),    # mic leakage moved to S1
            (3, 23000, 25000, 'self', (None, 'self')),  # re-run lost the old speaker
        ])
        result, out = run('--db', str(self.db), '--recording', 'r1')
        self.assertEqual((result['speech_s'], result['wrong_s'], result['unassigned_s']),
                         (10.0, 0, 0))
        self.assertEqual(result['self_s'], 15.0)
        self.assertIn('own voice (self, not scored): 15.0 s', out)

    def test_confirmed_line_counts_as_right(self):
        make_db(self.db, lines=[(0, 0, 5000, 'S1', ('S1', 'S1'))])
        result, _ = run('--db', str(self.db), '--recording', 'r1')
        self.assertEqual((result['corrected'], result['wrong_s'], result['unassigned_s']), (1, 0, 0))

    def test_writes_corrected_speakers_to_json(self):
        make_db(self.db)
        out = self.root / 'lines.json'
        run('--db', str(self.db), '--recording', 'r1', '--out', str(out))
        lines = json.loads(out.read_text())
        self.assertEqual(lines[1], {'start': 10.0, 'end': 14.0, 'speaker': 'S2', 'predicted': 'S1'})
        self.assertEqual(lines[2]['predicted'], None)
        self.assertEqual(lines[4], {'start': 20.0, 'end': 25.0, 'speaker': None, 'predicted': 'S1'})
        self.assertNotIn('secret', out.read_text())

    def test_old_schema_gives_a_message(self):
        make_db(self.db, version=10)
        with self.assertRaises(SystemExit) as e:
            run('--db', str(self.db), '--recording', 'r1')
        self.assertIn('schema v10', str(e.exception.code))

    def test_refuses_tracked_path_in_repository(self):
        make_db(self.db)
        out = REPO / 'eval' / 'diarization' / 'corrections-test-output.json'
        with self.assertRaises(SystemExit) as e:
            run('--db', str(self.db), '--recording', 'r1', '--out', str(out))
        self.assertIn('refusing', str(e.exception.code))
        self.assertFalse(out.exists())

    def test_allows_ignored_path_in_repository(self):
        make_db(self.db)
        out = REPO / 'eval' / 'diarization' / '__pycache__' / 'corrections-test-output.json'
        out.parent.mkdir(exist_ok=True)
        try:
            run('--db', str(self.db), '--recording', 'r1', '--out', str(out))
            self.assertTrue(out.exists())
        finally:
            out.unlink(missing_ok=True)


if __name__ == '__main__':
    unittest.main()
