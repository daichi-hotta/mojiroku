# 0028. Replace Reverb v1 with pyannote-segmentation-3.0 for diarization

- Status: Accepted. Supersedes the segmentation choice in [ADR-0009](./ADR-0009_話者分離スパイク結果.md). The release quality check passed on 2026-08-21.
- Date: 2026-08-21

See [ADR-0004](./ADR-0004_話者分離はsherpa-onnxで実現.md) for sherpa-onnx, [ADR-0018](./ADR-0018_話者ライブラリの声紋照合.md) for embeddings and [ADR-0027](./ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) for the license review.

## Context

While checking third-party licenses for `NOTICE`, we found that [ADR-0009](./ADR-0009_話者分離スパイク結果.md) incorrectly
listed `reverb-diarization-v1` as MIT. The Rev Model Non-Production License limits
models, derivatives and outputs to noncommercial, non-production use (§3.2).
Section 4.2 extends restrictions to outputs, including the minutes themselves.
Section 1.1 applies regardless of source, including k2-fsa's ONNX conversion.
Work meetings fall outside both Personal and Non-Production use. This rules out
our intended use.

## Decision

Use the [ONNX conversion](https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2)
of `pyannote/segmentation-3.0` (MIT License, Copyright (c) 2022 CNRS).
Save the 5,992,913-byte f32 `model.onnx` as `sherpa-pyannote-segmentation-3-0.onnx`.
The int8 file is 1,540,506 bytes. Metadata matches Reverb v1, with
`window_size=160000`, `receptive_field_size=991`, `receptive_field_shift=270` and
`model_type=pyannote-segmentation-3.0`. Keep `diarization/` code and
`nemo_en_titanet_large.onnx` embeddings unchanged.

The crate's `OfflineSpeakerSegmentationModelConfig` exposes only `pyannote`.
Sortformer, DiariZen and MSDD would require custom loaders. Of the three assets under
`speaker-segmentation-models`, both Reverb versions share the Rev license. Pyannote
is the remaining choice. We will not seek a paid Rev license given the $0 goal.

We compared `pyannote/speaker-diarization-community-1` (CC-BY-4.0). Its segmentation
weights match seg-3.0 byte for byte. The improvements concern clustering that
sherpa-onnx does not implement.

## Verification

The release comparison passed on 2026-08-21 using the same 600 s Japanese meeting
excerpt as ADR-0009. See [scripts and instructions](../../eval/diarization/).

### Reproduce the baseline first

| Reverb at 0.80 | ADR-0009 | Rerun |
|---|---|---|
| Segments / clusters | 34 / 11 | 34 / 11 |
| Baseline purity A/B/C | 75 / 72 / 97% | 75 / 73 / 97% |
| Baseline oracle agreement | 77% | 77% |
| Baseline coverage | 98–99% | 99 / 98 / 98% |
| Consolidated A/B/C | 94 / 79 / 97% | 94 / 80 / 97% |

All results were within one percentage point. We used the production floor
`max(15s, 6% × total labeled duration)` rather than the spike's fixed 30 s.
Reverb's 35.6 s floor produced the same three speakers.

### 1. All ground-truth frames, following ADR-0009

| Method at 0.80 | Clusters | A | B | C | Separate | Oracle agreement | Coverage A/B/C |
|---|---|---|---|---|---|---|---|
| Reverb baseline | 11 | 75% | 73% | 97% | Yes | 77% | 99/98/98% |
| Reverb consolidated | 3 | 94% | 80% | 97% | Yes | 85% | 99/98/98% |
| Pyannote baseline | 11 | 58% | 57% | 79% | Yes | 61% | 72/64/79% |
| Pyannote consolidated | 3 | 69% | 62% | 79% | Yes | 66% | 72/64/79% |

The apparent gap largely reflects coverage. The approximate manual intervals include
silence. Silero VAD found 181 s of non-speech in 559 s of ground truth. Reverb
labeled 593 of 600 s, earning credit even for silence.

| Against Silero VAD | Recall | Precision | Labeled duration |
|---|---|---|---|
| Reverb 0.80 | 99.7% | 67.3% | 589 s |
| Pyannote 0.80 | 92.0% | 91.9% | 398 s |

Pyannote's total nearly matches the 398 s of speech detected by VAD.

### 2. Speech frames only, intersecting ground truth and VAD (378 s)

| Method at 0.80 | Clusters | A | B | C | Separate | Oracle agreement | Coverage A/B/C |
|---|---|---|---|---|---|---|---|
| Reverb baseline | 11 | 83% | 88% | 99% | Yes | 89% | 100/100/100% |
| Reverb consolidated | 3 | 100% | 93% | 99% | Yes | 95% | 100/100/100% |
| Pyannote baseline | 11 | 79% | 81% | 97% | Yes | 84% | 96/89/97% |
| Pyannote consolidated | 3 | 93% | 88% | 97% | Yes | 90% | 96/89/97% |

We report both tables so readers can see the original measure and the effect of
excluding silence.

### Threshold sweep after consolidation, using table 2

| Threshold | Reverb A/B/C (oracle) | Pyannote A/B/C (oracle) |
|---|---|---|
| 0.70 | 100/97/99 (98%) | 93/87/97 (90%) |
| 0.75 | 100/96/99 (97%) | 93/88/97 (90%) |
| 0.80 | 100/93/99 (95%) | 93/88/97 (90%) |
| 0.85 | 100/93/99 (95%) | 93/88/97 (90%) |
| 0.90 | 100/93/99 (95%) | 93/88/97 (90%) |

Every threshold kept three separate speakers without supplying the count.
With a 23.5 s anchor floor Pyannote barely changed. Keep `DEFAULT_THRESHOLD=0.80`
and the existing anchor constants.

### Error breakdown

| Consolidated at 0.80 | Wrong speaker | Unassigned |
|---|---|---|
| Reverb | 15.9 s (4.2%) | 1.3 s (0.3%) |
| Pyannote | 6.8 s (1.8%) | 30.2 s (8.0%) |

For B, Reverb misassigned 15.6 s and Pyannote left 25.5 s unassigned. Pyannote
more than halved wrong attribution. In minutes, naming the wrong speaker is worse
than leaving a blank.

### 3. Approximate the app's segment-level assignment

`merge.rs` assigns speakers by overlap with whole utterances. Using VAD segments
as proxies for STT segments gave the following results at every threshold.

| Method | A | B | C | Weighted | Unassigned speech |
|---|---|---|---|---|---|
| Reverb 0.80 | 100% | 96% | 100% | 97% | 0.0 s |
| Pyannote 0.80 | 97% | 98% | 100% | 98% | 1.3 s |

Only 1.3 of the 30.2 unassigned seconds remained at segment level. This and fewer
wrong speakers justify passing despite the five-point deficit in frame-level
oracle agreement (90% versus 95%).

### Interval differences on speech frames

- Regressions from Reverb to Pyannote occurred at 135–405 s (B, 167 s of speech,
  98% to 86%, about 26 s unassigned), 0–20 s (A, 11 s, 100% to 82%) and 465–480 s
  (A, 9 s, 98% to 83%).
- Gains occurred at 72–82 s (B, 4 s, 0% to 95%, previously all misassigned) and
  525–555 s (B, 28 s, 73% to 87%).

### Performance

Pyannote took 0.048× real time versus Reverb's 0.069× (29.1 s versus 43.0 s on
600 s). Consolidation embeddings added 2.8 s versus 3.6 s. The f32 models were
6.0 MB and 9.5 MB respectively.

## Consequences and limitations

- Best one-to-one segment agreement on two other real recordings was 99.4% and
  69.6%. About 30% of assignments changed in the larger group. Without labels
  we cannot judge which is right.
- The public CALLHOME-Japanese comparison (arXiv 2509.26177) reported 28.8% DER
  for the full pyannote 3.1 pipeline. We use sherpa threshold clustering and custom
  consolidation. No published Reverb Japanese numbers were available. Public data
  cannot establish a winner.
- Older caches retain an unused 9.5 MB `sherpa-reverb-diarization-v1.onnx`.
  Existing database results remain from Reverb until rerun. Unchanged TitaNet
  embeddings preserve speaker library matching ([ADR-0018](./ADR-0018_話者ライブラリの声紋照合.md)).
- The gate uses one roughly labeled recording to match [ADR-0009](./ADR-0009_話者分離スパイク結果.md). Formal DER remains
  unmeasured. Silero is imperfect and Pyannote really did miss 30.2 s flagged by
  VAD at frame level. Repeat table 3 with actual Whisper output.
- About 26 s of misses fell in one long monologue. Check quiet speech and short
  replies in other long turns. Overlap counts in 100 ms frames were 41 for
  Pyannote and 71 for Reverb.
