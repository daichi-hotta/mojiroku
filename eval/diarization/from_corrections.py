"""Measure wrong speakers in one recording from the lines the user corrected (Issue #340).

Reads the app's history DB read-only. Prints numbers only: no meeting text, title or
speaker names. Corrections exist only where the user noticed an error, so the rates
are a lower bound.
"""
import argparse
import json
from pathlib import Path
import sqlite3
import subprocess

MIN_SCHEMA = 11  # speaker_corrections (Issue #332)
REPO = Path(__file__).resolve().parents[2]
SELF = 'self'  # merge::SELF_SPEAKER_ID: the user of a meeting, found by loudness and not by voice (ADR-0085)


def load_lines(db, recording):
    """Return [(start_s, end_s, speaker, predicted)] per line; speaker is the corrected one."""
    try:
        conn = sqlite3.connect(Path(db).resolve().as_uri() + '?mode=ro', uri=True)
    except sqlite3.Error as e:
        raise SystemExit(f'cannot open {db}: {e}')
    try:
        version = conn.execute('PRAGMA user_version').fetchone()[0]
        if version < MIN_SCHEMA:
            raise SystemExit(f'database schema v{version} has no speaker corrections; '
                             f'open it once with a current mojiroku (v{MIN_SCHEMA}+)')
        rows = conn.execute(
            'SELECT s.start_ms, s.end_ms, s.speaker_id, c.idx IS NOT NULL, c.predicted, c.corrected '
            'FROM segments s LEFT JOIN speaker_corrections c '
            'ON c.recording_id = s.recording_id AND c.idx = s.idx '
            'WHERE s.recording_id = ? ORDER BY s.idx', (recording,)).fetchall()
    except sqlite3.Error as e:
        raise SystemExit(f'cannot read {db}: {e}')
    finally:
        conn.close()
    if not rows:
        raise SystemExit('no lines for this recording id')
    lines = []
    for start, end, current, corrected_row, predicted, corrected in rows:
        if corrected_row:
            lines.append((start / 1000, end / 1000, corrected, predicted, True))
        else:
            lines.append((start / 1000, end / 1000, current, current, False))
    return lines


def score(lines):
    total = wrong = unassigned = removed = own = 0.0
    for start, end, speaker, predicted, _ in lines:
        length = end - start
        if SELF in (speaker, predicted):
            own += length  # mic track or mic leakage (ADR-0050), not a diarization error
            continue
        if speaker is None:
            if predicted is not None:
                removed += length  # the user removed a speaker the model gave
            continue
        total += length
        if predicted is None:
            unassigned += length
        elif predicted != speaker:
            wrong += length
    return {'lines': len(lines), 'corrected': sum(1 for line in lines if line[4]),
            'speech_s': total, 'wrong_s': wrong, 'unassigned_s': unassigned,
            'removed_s': removed, 'self_s': own}


def check_out_path(out):
    path = Path(out).resolve()
    if path.is_relative_to(REPO):
        ignored = subprocess.run(['git', '-C', str(REPO), 'check-ignore', '-q', str(path)])
        if ignored.returncode != 0:
            raise SystemExit(f'refusing to write inside the repository: {out} is not git-ignored')
    return path


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--db', required=True)
    parser.add_argument('--recording', required=True)
    parser.add_argument('--out')
    args = parser.parse_args(argv)
    out = check_out_path(args.out) if args.out else None
    lines = load_lines(args.db, args.recording)
    result = score(lines)

    def share(seconds):
        return seconds / result['speech_s'] * 100 if result['speech_s'] else 0.0

    print(f"lines: {result['lines']}  corrected: {result['corrected']}")
    print(f"lines with a speaker: {result['speech_s']:.1f} s")
    print(f"wrong speaker: {result['wrong_s']:.1f} s ({share(result['wrong_s']):.1f}%)")
    print(f"unassigned: {result['unassigned_s']:.1f} s ({share(result['unassigned_s']):.1f}%)")
    print(f"removed speaker: {result['removed_s']:.1f} s ({share(result['removed_s']):.1f}%)")
    print(f"own voice (self, not scored): {result['self_s']:.1f} s")
    if out:
        out.write_text(json.dumps([
            {'start': start, 'end': end, 'speaker': speaker, 'predicted': predicted}
            for start, end, speaker, predicted, _ in lines], indent=1) + '\n')
    return result


if __name__ == '__main__':
    main()
