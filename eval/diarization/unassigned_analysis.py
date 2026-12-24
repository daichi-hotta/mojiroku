"""Classify frames where GT and VAD indicate speech but no speaker was assigned.

The pyannote comparison in ADR-0028 left 30.2 seconds (8.0%) unassigned.
Issue #5 calls for classifying these gaps before tuning thresholds.

Use GT ∩ VAD as in table 2 of vad_analysis.py to exclude silence in coarse GT labels.

Report both raw and consolidated segments so the effect of consolidation is visible.
The 8.0% in ADR-0028 was measured after consolidation.

    RESULT=results/pyannote_th0.80.json ./venv/bin/python unassigned_analysis.py
"""

import json
import os
import sys
from collections import defaultdict

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from metrics import FRAME, GT, NF, consolidate, frame_labels, gt_frames  # noqa: E402

RESULT = os.environ.get("RESULT", "results/pyannote_th0.80.json")
VAD = os.environ.get("VAD", "vad.json")
SHORT_S = 0.5      # Short-turn cutoff. Embeddings are less stable for shorter turns.
NEAR_TURN_S = 0.3  # Window around speaker changes where overlap and onset errors should concentrate.


def runs(flags):
    """Group runs of True into (start frame, end frame) pairs."""
    out, start = [], None
    for i, v in enumerate(flags):
        if v and start is None:
            start = i
        elif not v and start is not None:
            out.append((start, i))
            start = None
    if start is not None:
        out.append((start, len(flags)))
    return out


def report(name, labels, g, speech, turns, gt_edges):
    denom = (g != "") & speech
    unassigned = denom & (labels == -1)
    n_d, n_u = int(denom.sum()), int(unassigned.sum())
    print(f"── {name} ──")
    print(f"  Speech (GT ∩ VAD): {n_d * FRAME:.1f} s")
    print(f"  Unassigned          : {n_u * FRAME:.1f} s ({100 * n_u / max(1, n_d):.1f}%)")

    rs = runs(unassigned.tolist())
    print(f"  Continuous gaps        : {len(rs)}")

    by_len = defaultdict(lambda: [0, 0.0])
    near_turn, at_edge = [0, 0.0], [0, 0.0]
    by_spk = defaultdict(float)
    for a, b in rs:
        dur = (b - a) * FRAME
        k = (f"< {SHORT_S} s" if dur < SHORT_S else
             "0.5–1 s" if dur < 1.0 else "1–3 s" if dur < 3.0 else "≥ 3 s")
        by_len[k][0] += 1
        by_len[k][1] += dur
        if turns and min(abs(a - t) for t in turns) * FRAME <= NEAR_TURN_S:
            near_turn[0] += 1
            near_turn[1] += dur
        if a in gt_edges or (b - 1) in gt_edges:
            at_edge[0] += 1
            at_edge[1] += dur
        by_spk[g[a]] += dur

    print("  By length:", "  ".join(
        f"{k}={by_len[k][0]} gaps/{by_len[k][1]:.1f}s" for k in
        ["< 0.5 s", "0.5–1 s", "1–3 s", "≥ 3 s"] if by_len[k][0]))
    print(f"  Near speaker changes  (±{NEAR_TURN_S}s): {near_turn[0]} / {near_turn[1]:.1f} s")
    print(f"  At a GT boundary          : {at_edge[0]} / {at_edge[1]:.1f} s")
    print("  By GT speaker:", "  ".join(f"{s}={by_spk[s]:.1f}s" for s in sorted(by_spk) if s))

    # Normalize by each speaker's speech duration so frequent speakers do not dominate unassigned
    # totals.
    print("  Unassigned share by speaker:", "  ".join(
        f"{s}={100 * int((unassigned & (g == s)).sum()) / max(1, int((denom & (g == s)).sum())):.1f}%"
        for s in sorted({x for x in g if x})))

    longest = sorted(rs, key=lambda r: r[1] - r[0], reverse=True)[:5]
    print("  Longest first:", "  ".join(
        f"{a * FRAME:.1f}–{b * FRAME:.1f}s({(b - a) * FRAME:.1f}s,{g[a]})" for a, b in longest))
    print()


def main() -> int:
    g = gt_frames()
    speech = np.zeros(NF, dtype=bool)
    for a, b in json.load(open(VAD)):
        speech[int(round(a / FRAME)):int(round(b / FRAME))] = True

    turns = [i for i in range(1, NF) if g[i] != g[i - 1] and g[i] and g[i - 1]]
    gt_edges = set()
    for a, b, _ in GT:
        gt_edges.add(int(round(a / FRAME)))
        gt_edges.add(int(round(b / FRAME)) - 1)

    d = json.load(open(RESULT))
    z = np.load(RESULT[:-5] + ".npz")
    print(f"Model {d['model']} / threshold {d['threshold']} / clusters {d['n_clusters']}\n")

    report("Raw segments", frame_labels(d["segments"])[0], g, speech, turns, gt_edges)
    cons = consolidate(d["segments"], z["embs"], z["ok"])[0]
    report("After consolidation (as in ADR-0028)", frame_labels(cons)[0], g, speech, turns, gt_edges)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
