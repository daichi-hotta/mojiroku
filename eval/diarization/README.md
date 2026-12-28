# Speaker diarization evaluation

Use this harness to reproduce the August 21, 2026 release check in
[ADR-0028](../../docs/decisions/ADR-0028_話者分離segmentationをpyannoteに差し替え.md).
It compares speaker purity before and after switching from reverb-diarization-v1
to pyannote-segmentation-3.0.

The hand-labeled ground truth (GT) came from the experiment in
[ADR-0009](../../docs/decisions/ADR-0009_話者分離スパイク結果.md). On August 21 we
recovered the original values from the session transcript and saved them unchanged
in `gt_adr0009.py`.

## Prepare the private recording

The original meeting audio, recording ID, title and participant names are private.
The labels use A, B and C. To reproduce the original measurement, use the recording
ID in the author's private notes to look up the recording in the local history database.

```bash
sqlite3 "$HOME/Library/Application Support/com.daichihotta.mojiroku/mojiroku.db" \
  "SELECT id, duration_ms FROM recordings WHERE id = '<recording-id>';"
```

Extract minutes 3 through 13 as 600 seconds of 16 kHz mono audio. GT timestamps
are relative to this excerpt.

```bash
mkdir -p /tmp/purity-ab && cd /tmp/purity-ab
SRC="$HOME/Library/Application Support/com.daichihotta.mojiroku/recordings/<recording-id>.wav"
ffmpeg -y -ss 180 -t 600 -i "$SRC" -ac 1 -ar 16000 jp_3to13.wav -loglevel error
```

## What caused the 8.0% of unassigned frames?

On August 22, 2026, `unassigned_analysis.py` found gaps inside turns. Adjusting
the clustering threshold is unlikely to close these gaps.

| Metric | Result |
|---|---|
| Unassigned speech | 30.2 s of 378.1 s (8.0%) |
| Continuous gaps | 68 total. 37 under 0.5 s, 29 from 0.5 to 1 s, 2 from 1 to 3 s |
| Longest gap | 1.0 s |
| Within 0.3 s of a speaker change | 0 |
| Touching a GT boundary | 0 |
| Unassigned share per speaker | A 4.2%, B 10.6%, C 2.7% |

Silero marked these short gaps as speech while pyannote produced no segments.
Breaths and pauses may explain them. Speaker B had a continuous 270-second turn
and a gap rate 2.5 times A's even after normalizing by speech duration.

Consolidation reassigns clusters to anchors and leaves uncovered frames unchanged.
At the utterance level, `product_proxy.py` reduced unlabeled speech from 30.2 to
1.3 seconds (96% of the gaps disappeared). Assigning the dominant speaker across
an utterance absorbs short gaps. Frame-level gaps alone may therefore be a poor
measure of what users see.

## Environment and models

Pin `sherpa-onnx` to the tested version, 1.13.3. An unpinned install at the time
selected 1.13.6.

```bash
cd /tmp/purity-ab
python3 -m venv venv
./venv/bin/pip install "sherpa-onnx==1.13.3" numpy soundfile
```

Use pyannote and reverb for segmentation and TitaNet for embeddings. Reverb
serves as the baseline only. Use Silero as the speech reference.

```bash
cd /tmp/purity-ab
# pyannote-segmentation-3.0 (MIT, CNRS)
curl -sL -O https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2
shasum -a 256 sherpa-onnx-pyannote-segmentation-3-0.tar.bz2
# 24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488
tar xjf sherpa-onnx-pyannote-segmentation-3-0.tar.bz2   # model.onnx = 5,992,913 bytes (f32)

# Reference VAD (Silero)
curl -sL -O https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx
```

The scripts read `nemo_titanet_large.onnx` and `sherpa-reverb-diarization-v1.onnx`
from `~/Library/Application Support/com.daichihotta.mojiroku/models/`.

## Run the comparison

The scripts use the fixed directory `/tmp/purity-ab` from the original run.
Copy them there from the repository root.

```bash
mkdir -p /tmp/purity-ab && cp eval/diarization/*.py /tmp/purity-ab/
cd /tmp/purity-ab
./venv/bin/python run_infer.py
./venv/bin/python make_vad.py
./venv/bin/python metrics.py
./venv/bin/python vad_analysis.py
./venv/bin/python detail.py
./venv/bin/python product_proxy.py
./venv/bin/python unassigned_analysis.py
```

`gt_adr0009.py` preserves the original labels. You do not need to run it.
`metrics.py` embeds the same array for use by the other scripts.

| Script | Output |
|---|---|
| `run_infer.py` | Raw segments and per-turn TitaNet embeddings in `results/` for each model and threshold |
| `make_vad.py` | Silero speech intervals in `vad.json` for table 2 onward |
| `metrics.py` | Table 1. Purity, coverage and oracle agreement over all GT frames per ADR-0009. Also implements consolidation |
| `vad_analysis.py` | Table 2. Purity over GT ∩ VAD speech, plus segmentation recall and precision |
| `detail.py` | Changes by GT interval, including wrong speakers and unassigned frames |
| `product_proxy.py` | Table 3. Utterance-level speaker assignment as in `merge.rs` |
| `unassigned_analysis.py` | Gap length, distance from speaker changes and speaker breakdown (#5, step 2) |

## Fixed parameters

Record any changes to these settings alongside the results.

- Cluster with `num_clusters=-1` so the model must infer the count. Sweep thresholds
  of 0.70, 0.75, 0.80, 0.85 and 0.90.
- Set segmentation to `min_duration_on=0.3`, `min_duration_off=0.5` and `num_threads=4`.
- Use the same 192-dimensional `nemo_titanet_large.onnx` with four threads for both models.
- Follow `crates/mojiroku-core/src/diarization/` for consolidation. Expand or trim
  windows around the center to 0.3–120 seconds. Use an anchor floor of
  `max(15 s, 6% of labeled duration)`. L2-normalize embeddings and centroids,
  then assign each turn to the closest anchor centroid by cosine similarity.
- Assign 100 ms frames by greatest overlap. Break ties by earliest start.

Keep `results/`, `vad.json`, `metrics.json`, audio and models outside the repository.
The verification section of ADR-0028 records the measured results.

## Estimate error rates from user corrections (#340)

`from_corrections.py` measures error duration for a single recording using
`speaker_corrections` (schema v11 and later). It opens the history database
read-only, uses only the standard library and reports numbers without meeting text,
titles or names.

```bash
python3 eval/diarization/from_corrections.py \
  --db "$HOME/Library/Application Support/com.daichihotta.mojiroku/mojiroku.db" \
  --recording <recording-id> --out /tmp/corrections.json
```

- **Wrong speaker** counts time when predicted and corrected speakers differ and both exist.
- **Unassigned** counts time when the user added a missing speaker.
- **Removed** counts time when the user removed a predicted speaker, for example on noise.
  Report the rate against the same denominator but exclude these rows from it.
- **Own voice** reports rows with `self` on either side separately. Exclude these
  mic turns from all other counts. Moves between the mic and remote tracks can
  indicate audio leakage (ADR-0050).
- Divide by the total duration of rows with a speaker after corrections. A new
  prediction matching an earlier correction counts as correct.
- Rerunning speaker detection replaces `predicted` (ADR-0060). The comparison then
  uses the latest predictions and the corrections users made against earlier results.
- `--out` writes JSON entries with `{start, end, speaker, predicted}` in seconds.
  `speaker` is the corrected label. Inside the repository, only Git-ignored paths are allowed.

These rates are lower bounds because users only correct mistakes they notice.
Unedited rows count as correct.

## Public brief-speaker regression

`check_brief_speakers.py` checks four checksum-pinned WAVs from the provider's
[speaker-segmentation release](https://github.com/k2-fsa/sherpa-onnx/releases/tag/speaker-segmentation-models):
`0-four-speakers-zh.wav` and `1-two-speakers-en.wav` through `3-two-speakers-en.wav`.
Download them into an untracked directory; audio is not bundled in this repository.
The harness derives single-speaker and unequal-participation controls, executes
one product CLI at a time, and records binary/model/audio hashes. Speaker counts
are a focused retention gate, not independent diarization error rates (ADR-0040).

```sh
cargo build --release -p mojiroku-core --example diarize_cli
python3 eval/diarization/check_brief_speakers.py \
  --audio-dir /path/to/provider-wavs --models /path/to/models \
  --binary target/release/examples/diarize_cli \
  --baseline /path/to/previous/diarize_cli --output /tmp/brief-speaker-results
```

## Lines with the right speaker (ADR-0067)

`diarize_cli` runs Nemotron when it gets the path of the `mojiroku-stt` program. `score_lines.py`
then counts the transcript lines that get the right person. ADR-0067 used the AMI meetings IS1009a,
TS3003a and EN2002b (single distant microphone, CC BY 4.0). Its lines are the reference utterances of a
second or more, so the numbers do not depend on a transcription model.

```sh
cargo build --release -p mojiroku-core --example diarize_cli && cargo build --release -p mojiroku-stt
MOJIROKU_DEBUG_TURNS=/tmp/turns.json target/release/examples/diarize_cli \
  /path/to/audio.wav /path/to/models --nemotron target/release/mojiroku-stt
python3 eval/diarization/score_lines.py --reference /tmp/reference.json --lines /tmp/lines.json \
  --turns /tmp/turns.json
```

The script now counts all turns of a speaker in a line together, as the app does since ADR-0083. The numbers in
ADR-0067 and ADR-0070 were counted with the longest single turn, so score both models again before comparing
with them.

Add `--breakdown` to the scoring command to see where lines get the wrong speaker or no speaker (#5).
It groups lines twice, by length (under one second or at least one second) and by how many people
speak in the reference (one or several, including people who speak in turn). Include short lines in
`lines.json` to measure short replies. Lines without reference speech stay out of all counts.
The label pairing is fixed for the whole recording. When several pairings score equally well, the
first in sorted order wins, so a small group can depend on a tie. No speaker names or text are printed.

The scorer rounds timestamps to milliseconds before comparing durations, as the app uses integer
milliseconds and gives equal turns to the first speaker. It measures attribution on fixed lines.
It does not simulate the sentence cuts made during transcription.

Without `--nemotron` the same command measures pyannote with clustering. The script's own help describes
the two JSON files. Keep them outside the repository for private recordings.

`--speakers <number>` gives pyannote the number of people instead of the threshold (#482). Nemotron takes
none. [ADR-0070](../../docs/decisions/ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md) has the
numbers of 11 recordings. Their audio and speaker times are public:

- English: the `sdm` part of
  [diarizers-community/ami](https://huggingface.co/datasets/diarizers-community/ami) (CC BY 4.0).
- Japanese: A0022_S0003, A0050_S0001 and A0088_S0004 of
  [Magic Data's conversations](https://huggingface.co/datasets/MagicDataTech/Japanese_Spontaneous_Conversation_Training_Dataset).
  Add the two WAVs of a conversation together, convert to 16 kHz, and use only the rows with the
  speaker's own ID as the reference.

## Speaker consistency regression

Use `check_consistency.py` for annotated recordings so a correct total speaker count
cannot hide one voice split across labels or multiple voices merged together.
The reference JSON contains `audio_sha256` and `intervals`, a list of
`[start_seconds, end_seconds, anonymous_speaker]`. Keep private recordings and their
references outside tracked files. The existing 600-second fixture and `GT` intervals
above can be used without collecting new annotations.

```sh
python3 eval/diarization/check_consistency.py \
  --audio /path/to/fixture.wav --reference /path/to/reference.json \
  --models /path/to/models --baseline /path/to/v0.6.1-diarize_cli \
  --binary /path/to/candidate-diarize_cli --output /tmp/consistency-results
python3 -B -m unittest discover -s eval/diarization -p 'test_*.py'
```

The gate requires at least 95% dominant-label share within assigned frames for each
annotated speaker, different dominant labels across speakers, and coverage no more
than one percentage point below baseline. Coarse time annotations are not a complete
DER benchmark. See ADR-0041 for the cleanup policy and its limitations.

## Real transcript lines with two people in them (ADR-0083)

[Lines with the right speaker](#lines-with-the-right-speaker-adr-0067) scores the lines of the reference.
This section scores what the app writes: Whisper's own lines with the Nemotron turns. The data are the first
10 minutes of three Japanese phone conversations of
[Magic Data](https://huggingface.co/datasets/MagicDataTech/Japanese_Spontaneous_Conversation_Training_Dataset)
(A0022_S0003, A0050_S0001, A0088_S0004). Counted are the characters that stand in the reference text of only
one of the two people.

| Rule | Characters under the wrong person, of 6,418 | Lines split, of 461 |
|---|---|---|
| Longest single turn in the line (before) | 279 (4.3%) | 0 |
| All turns of a person together | 205 (3.2%) | 0 |
| Split between sentences, lead of 20% (the app) | 97 (1.5%) | 23 |
| Split between sentences, lead of 40% | 113 (1.8%) | 20 |
| Split between sentences, lead of 60% | 126 (2.0%) | 17 |

The lead is a part of the time in which anybody speaks in the sentence. A turn that mostly lies outside the
line and reaches less than half a second into it does not count, unless it covers half of the line, or the same
person speaks longer in the line with their other turns, or more than 1.5 times as long in it as everybody else.

The gain is in lively Japanese talk: in the first 10 minutes of the English AMI meetings TS3003a and EN2002b,
76 of 1,666 words stood under the wrong person before and 68 after, with one line split.

## Does one correction tell about other lines? (ADR-0086)

No. The data are three Japanese phone conversations of Magic Data (A0022_S0003, A0050_S0001, A0088_S0004) and three
AMI meetings with one distant microphone (EN2002b, TS3003a, IS1009a), each in full, with the Nemotron turns.

1. Take the reference lines of at least a second (1,893) and give each the speaker of the app, as in
   `score_lines.py`. 146 are wrong.
2. Make a TitaNet voiceprint of every line, from 1 to 10 seconds around its middle.
3. The voiceprint of a speaker is the average over their lines, weighted by length up to 10 seconds.
4. Correct one wrong line, make both averages again, and move the lines of the old speaker for which a rule holds.
   Count the moved lines that were wrong and are right now, and those that were right.

ADR-0086 has the numbers of four rules.
