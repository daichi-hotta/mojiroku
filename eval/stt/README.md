# Transcription evaluation

Compare greedy decoding and beam search (width 5) through the **real file pipeline**:
audio decode → Silero VAD → Whisper → original-time timestamp mapping. The runner
invokes `transcribe_cli`; there is no separate Python speech model.

This is a **sanity check on read speech, not a meeting-quality benchmark**. FLEURS
does not test overlapping speakers, conversational backchannels, long recordings,
or Japanese/English switching within a meeting. Real-use feedback after release
decides whether the app is better. No manual transcription or labelling is required.

Related: [#76](https://github.com/daichi-hotta/mojiroku/issues/76),
[#77](https://github.com/daichi-hotta/mojiroku/issues/77).

## Data and attribution

[FLEURS](https://huggingface.co/datasets/google/fleurs), by the FLEURS authors
([2022 paper](https://arxiv.org/abs/2205.12446)), is distributed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The harness downloads
the Japanese `ja_jp` and English `en_us` **test** archives and their existing
transcripts from revision `70bb2e84b976b7e960aa89f1c648e09c59f894dd`.
Archive and TSV SHA-256 hashes are pinned in `download.py`. Each file is tried up
to 5 times on HTTP 429, 500, 502, 503 or 504, timeouts and dropped connections, waiting `Retry-After`
seconds or 5, 10, 20, 40 s (at most 60 s); a 404 or checksum mismatch fails at once.

The first download is about 739 MB; extracted samples need additional disk space.
Audio, reference text, and raw predictions stay in ignored `cache/` and `results/`
directories. They are not part of the app or this repository. The downloader copies
selected WAVs unchanged. Scoring normalises the text as described below.

Selection sorts recording filenames by SHA-256 of `mojiroku-stt-v1:<filename>` and
takes the first N **per language**. The default is 20. This is independent of TSV
row order and Python's random-number generator. Sentence IDs can repeat across
speakers, so recording filenames are the unique keys. A larger N extends the same
sample; it does not resample it. The manifest records audio hashes, references,
duration, revision, selection rule, and attribution.

## Run

Use Python 3.10+ (standard library only) and the normal Rust/Apple Silicon build
environment. Commands below run from the repository root. First let the app finish
downloading its default Whisper and Silero models. The runner verifies their hashes
and rejects missing or different models before inference.

```bash
python3 eval/stt/download.py --limit 20
cargo build --release -p mojiroku-core --example transcribe_cli
python3 eval/stt/run.py \
  --manifest eval/stt/cache/fleurs-test-20.json \
  --models "$HOME/Library/Application Support/com.daichihotta.mojiroku/models"
```

Run with Metal GPU access. An agent sandbox that denies the GPU can crash the
bundled Metal backend before transcription starts. Do not disable GPU acceleration
to obtain a nominally comparable timing. Stop other transcription/summary jobs and
avoid builds during the measurement; the harness runs one ML process at a time.

Optional arguments:

- `download.py --limit 100`: 100 recordings per language. Archive downloads are cached.
- `download.py --cache /path`: keep data elsewhere; pass its manifest to the runner.
- `run.py --language-mode reference`: force `ja`/`en` from the dataset. The default
  is **auto**, the detection the app used before ADR-0051; `reference` matches today's
  fixed Japanese or English setting. Do not compare
  runs with different language modes as if only the decoder changed.
- `run.py --binary /path/to/transcribe_cli`: use a separately built executable.
- `run.py --output /path/to/new-directory`: choose an output directory; existing
  directories are rejected so previous results cannot be mixed into a new run.
- `run.py --timeout 600`: seconds per recording; errors abort the run.
- `run.py --comparison models`: compare turbo with full large-v3 q5_0, both using
  greedy decoding. The default `--comparison decoders` still compares greedy and
  beam 5 on turbo. Both model files must already be cached for the model comparison.
- `run.py --comparison cohere --language-mode reference`: compare turbo with Cohere
  Transcribe 2.0 ([ADR-0066](../../docs/decisions/ADR-0066_Offer_Cohere_Transcribe_as_a_trial_choice_in_its_own_process.md)).
  Build its program first with `cargo build --release -p mojiroku-stt`.

To inspect one file:

```bash
target/release/examples/transcribe_cli audio.wav /path/to/models auto greedy --json
target/release/examples/transcribe_cli audio.wav /path/to/models auto beam5 --json
```

The existing positional CLI and human-readable output still work. The added fourth
positional argument selects `default`, `greedy`, or `beam5`; an optional `--json`
follows it. JSON includes segments, selected decoder/model names, and pipeline time.
Use `--model ggml-large-v3-q5_0.bin` after the decoder to select full large-v3.
`--model` and `--json` may appear in either order. Omission keeps turbo. Unknown
model names fail rather than silently benchmarking a different model.

To download full large-v3 through the product's checksum-verified path, run one
sample first (the initial download time is excluded from later benchmark runs):

```bash
target/release/examples/transcribe_cli audio.wav /path/to/models auto greedy \
  --model ggml-large-v3-q5_0.bin --json
python3 eval/stt/run.py --comparison models --models /path/to/models
```

## Scoring and timing

- Japanese CER: Unicode NFKC width normalisation, remove Unicode punctuation and
  whitespace, then character edit distance divided by reference characters. The
  long-vowel mark is preserved. Numbers and kanji readings are not rewritten.
- English WER: NFKC, lowercase, remove straight/curly apostrophes within words,
  replace other Unicode punctuation with spaces, then whitespace-delimited word
  edit distance divided by reference words. Numbers are not expanded into words.
- Join English segments with a space and Japanese segments without one. Each
  recording is scored separately so errors cannot align across recordings.
- Aggregate by **total errors / total reference units**, not mean per-file rates.
  Empty predictions count as deletions. An empty normalised reference fails the
  run. Insertions can push CER/WER above 100%; rates are not clipped.
- Run one excluded warm-up per decoder, then alternate which decoder goes first
  for each recording. Both see exactly the same input and language setting.
- `pipeline_seconds` includes model loading, audio decode, VAD, and Whisper, with
  models already cached. `process_seconds` additionally includes executable launch
  and exit. Neither includes compilation or corpus download. RTF is total pipeline
  seconds / total audio seconds; lower is faster. This is not decoder-only timing.

`metadata.json` records model, binary, Rust source, manifest, scorer, and runner
hashes, Git revision/dirty state, platform, and language mode. `recordings.jsonl`
contains references, hypotheses, segments, errors, and timing for every call.
Per-call `.log` files keep stderr. `summary.json` is written **only if all pairs
succeed**. A VAD filtering failure rejects the run instead of silently scoring raw
audio. These outputs remain local; only aggregate numbers belong in public reports.

The normalisation identifier is `nfkc-punctuation-v1`; changing these rules requires
a new identifier and a fresh baseline. These scores are not directly comparable to
published FLEURS scores that use another normaliser, model, or language hint.

## Checks

```bash
python3 -m unittest discover -s eval/stt -p 'test_*.py' -v
cargo test -p mojiroku-core
```

Tests cover edit counts, width/punctuation handling, empty output, word boundaries,
weighted aggregation, and deterministic selection. Rust checks pin the effective
Whisper search width and the rolling-history guard for both decoder choices.

## Baseline

Measured 2026-09-05 on Apple M4 Max, 128 GiB RAM, macOS 26.6.2, release build with
Metal. Default large-v3-turbo q5_0, Silero v5.1.2, automatic language detection,
rolling text history disabled (ADR-0032), 20 recordings per language. Audio totals:
Japanese 260.40 s, English 199.66 s. One measured call per recording/decoder.

| Language | Decoder | Errors / reference units | CER / WER | Pipeline seconds | Process wall seconds |
|---|---|---:|---:|---:|---:|
| Japanese | Greedy | 29 / 1,058 characters | 2.74% | 17.78 | 20.91 |
| Japanese | Beam 5 | 33 / 1,058 characters | 3.12% | 19.80 | 23.40 |
| English | Greedy | 32 / 467 words | 6.85% | 18.23 | 20.96 |
| English | Beam 5 | 32 / 467 words | 6.85% | 19.39 | 21.41 |

Beam search improved / tied / worsened per-recording error counts on 1 / 16 / 3
Japanese recordings and 1 / 18 / 1 English recordings. It took 11.4% more Japanese
pipeline time and 6.3% more English pipeline time, without an aggregate accuracy
gain on this sample. **Keep greedy as the file default; live stays greedy.**
This small sample does not establish that beam search is worse in general, and
these absolute timings are not estimates for 16 GiB Macs or long meetings.

Baseline provenance: base commit `d026b91904c722437aabb1a31df85143863b8ce0` plus
this change; measured executable SHA-256
`39cab9cffd4ba2eba17f0c62b313fece4c452bbc86dcb07cb976764d84dc8b19`.
The decoder configuration retains whisper.cpp's existing temperature/fallback
defaults. Model checksums are in `run.py`; corpus checksums are in `download.py`.
The full default decision is in
[ADR-0033](../../docs/decisions/ADR-0033_Evaluate_beam_search_before_changing_the_default.md).

## Full large-v3 comparison

Measured 2026-09-05 on the same fixed 20-recording subsets and hardware above, using
greedy decoding and automatic language detection for both models. The initial
1,081,140,203-byte full-model download passed the product checksum check; all measured
calls reused cached models. Full-model SHA-256:
`d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1`.

| Language | Model | Errors / reference units | CER / WER | Pipeline seconds | Process wall seconds |
|---|---|---:|---:|---:|---:|
| Japanese | Turbo | 29 / 1,058 characters | 2.74% | 17.96 | 20.95 |
| Japanese | Full large-v3 | 29 / 1,058 characters | 2.74% | 28.61 | 32.54 |
| English | Turbo | 32 / 467 words | 6.85% | 20.73 | 24.95 |
| English | Full large-v3 | 27 / 467 words | 5.78% | 30.70 | 36.02 |

Full large-v3 made five fewer English word errors and the same aggregate number of
Japanese character errors. It used 1.59× Japanese and 1.48× English pipeline time.
Keep it **opt-in**, with turbo as the default; this small read-speech sample does
not establish a general accuracy advantage or meeting quality. The default/tier
decision still depends on real-use feedback. See
[ADR-0034](../../docs/decisions/ADR-0034_Offer_full_Whisper_large_v3_for_offline_transcription.md).

Model-comparison provenance: base commit `cf0452d` plus this change; measured
executable SHA-256 `5c5058146c7b4cff36c5b056c12112aee637313c5854226c14c14aaa3a06661a`.

## Private meetings with an exported transcript

`reference.py` compares a meeting saved in the app with the transcript exported from the
meeting tool (for example Zoom's `.vtt`/`.txt`). Both stay on the Mac. **The report is
numbers only**: CER with substitution/deletion/insertion counts, error categories,
anonymous reference speakers (`R1` spoke most), mojiroku speaker ids, 5-minute windows,
clock offset, segment diagnostics, and mic/system loudness. It never prints transcript
text, names, the reference file's content, or other recordings' titles; an unknown file
format is reported as line shapes (`[JJ] 99:99:99`). Exceptions print only their type and
line number. Use it on confidential meetings without opening them.

```bash
APP="$HOME/Library/Application Support/com.daichihotta.mojiroku"
# The saved transcript (read-only DB), plus loudness and a crosstalk simulation. The app
# already drops leaked mic segments since ADR-0050, so the simulation only shows the
# filter's effect on meetings transcribed before it; use the rerun below for newer ones.
python3 eval/stt/reference.py saved --db "$APP/mojiroku.db" --reference ~/Downloads/meeting.vtt \
  --title "<recording title>" --recordings "$APP/recordings"
# Fresh runs on the saved audio, filtered and unfiltered (ADR-0050) from one call each:
cargo build --release -p mojiroku-core --example meeting_cli
python3 eval/stt/reference.py rerun --db "$APP/mojiroku.db" --reference ~/Downloads/meeting.vtt \
  --title "<recording title>" --recordings "$APP/recordings" --models "$APP/models" \
  --meeting-binary target/release/examples/meeting_cli --variants full-greedy,turbo-greedy
```

- The reference is usually another automatic transcript. Treat CER as disagreement, and
  read the categories: fillers and kana/kanji spelling differ by style, not accuracy.
- Only the time both cover is scored: mojiroku text after the export stops, and reference
  text from before the recording started or after it stopped, are left out and counted.
  The clock offset comes from matched characters, so wall-clock exports (13:02:11) and
  relative ones both work. `--no-clip` scores everything.
- Alignment uses unique character n-gram anchors and exact edit distance between them, so
  a one-hour meeting aligns in well under a second. The count is an upper bound on the true
  edit distance; `unaligned_units` reports anything no anchor could place.
- `rerun --binary transcribe_cli` transcribes each track separately and merges them like
  `merge_tracks`; `--meeting-binary meeting_cli` runs the product's crosstalk filter and
  merge too. Speaker separation is skipped in both. Transcripts stay in memory; the
  optional `--json-out` aggregate report is the only file that stays. Keep that under the
  ignored `results/` folder and never commit it.
- While it runs, the script has the tracks a second time in `tmp...` folders of the system's
  temporary folder, because the app can replace them at any time. A script that is killed can
  leave several of them behind, with the sound of the meeting: delete them by hand.

## Mixed-language recordings

The **Japanese + English (slower)** setting re-detected language at speech pauses. The app
no longer offers it or Auto ([ADR-0051](../../docs/decisions/ADR-0051_Offer_only_Japanese_or_English_as_the_transcription_language.md));
the modes below remain for jobs queued by older versions and for evaluation. `auto` keeps the original fast path; `mixed` selects the new mode in
`transcribe_cli`. See [ADR-0036](../../docs/decisions/ADR-0036_Opt_in_language_switching_at_speech_pauses.md).

`mixed.py` builds four switching fixtures and two single-language controls from the
first three existing FLEURS samples per language. It preserves float PCM samples
and inserts one second of silence between clips. The resulting language boundaries
and reference text come from composition and corpus labels. This is a constructed
read-speech check, not evidence about natural code-switching or overlapping meetings.

```bash
python3 eval/stt/download.py --limit 20
python3 eval/stt/mixed.py prepare
cargo build --release -p mojiroku-core --example transcribe_cli
python3 eval/stt/mixed.py run \
  --models /path/to/models \
  --output eval/stt/results/mixed-turbo
```

Use a fresh output directory for each run. Source copies, composed audio, references,
and raw transcripts stay under ignored `cache/` and `results/` directories.
The manifest pins source and composed audio hashes and retains corpus attribution.
The run records model/binary/source/scorer hashes, warms up each mode, alternates
mode order, and executes one inference process at a time with Metal access.

The default gate requires `mixed` to pass every fixture. A mode passes only when:

- Each continuous language block retains nonempty text and has fewer errors than
  deleting the entire reference.
- Errors stay within the isolated-clip baseline plus the larger of two additional
  units or 5% of the reference units. `--extra-units` and `--extra-rate` expose these
  tolerances. CER/WER normalization and raw error counts are unchanged.
- Timestamps are valid and ordered, and no segment crosses a language boundary.

Adjacent clips in the same language are scored as one block, so a valid segment
spanning two same-language clips is not penalized as missing text. Isolated sources
are decoded with the same model and automatic detection before comparison. This
avoids mistaking existing errors, such as `A.D.` versus `AD`, for switching losses.
It still reports those errors; an English fixture gains one missing article in
mixed mode compared with its isolated result.

To check the optional full model once it is downloaded:

```bash
python3 eval/stt/mixed.py run --models /path/to/models \
  --model ggml-large-v3-q5_0.bin --modes mixed \
  --output eval/stt/results/mixed-full
```

To verify that ordinary Auto behavior remains unchanged, build `transcribe_cli`
from the comparison baseline in a separate worktree, then compare the existing
40-recording corpus. The check compares complete transcript objects, including
timestamps, and fails if any differ:

```bash
python3 eval/stt/mixed.py compare-auto \
  --baseline-binary /path/to/baseline/transcribe_cli \
  --models /path/to/models \
  --output eval/stt/results/auto-regression
python3 -m unittest discover -s eval/stt -p 'test_*.py' -v
```

Measured against `45dfae5` on Apple M4 Max, 128 GiB RAM, macOS 26.6.2:

| Check | Auto | Mixed |
| --- | --- | --- |
| Four switching recordings | 0/4 pass | 4/4 pass |
| Two constructed single-language controls | 2/2 pass | 2/2 pass |
| Pipeline time for the four switching recordings | 5.28 s | 12.61 s |
| Existing 40-recording corpus versus baseline Auto | 40/40 identical transcripts | Not the default path |
| Full large-v3 on the six constructed fixtures | Isolated-source baselines only | 6/6 pass |

The switching recordings total 225.74 seconds and reuse six source clips. The
2.39x measured cost is why the new mode is opt-in. Word-level switches without a
clear pause remain outside what these fixtures establish.

## Registered terms

This measures what the **Terms** setting ([ADR-0059](../../docs/decisions/ADR-0059_Give_Whisper_a_list_of_terms_before_every_audio_window.md))
changes: how many of the spoken names and technical words are written right, and whether a term
appears that nobody said.

`terms.json` has two lists of 16 to 18 terms per language. They were chosen from the FLEURS
sentences before any transcript was read. For each list, `terms.py` joins one clip of every sentence
that has its terms into a recording of 2 to 4 minutes, with all clips equally loud. It transcribes
the recording without terms, with its own list, and with the other list. No term of the other list
is spoken, so each one that appears is an error. A term counts as right when it is written as in the
list, apart from spaces, punctuation and capital letters.

```bash
python3 eval/stt/download.py --limit 647
cargo build --release -p mojiroku-core --example transcribe_cli
python3 eval/stt/terms.py ja --models /path/to/models --output eval/stt/results/terms-ja
```

`--audio quiet` lowers the recording by 40 dB and adds white noise 10 dB below the speech.
`--audio voices` puts three other speakers over it, together 5 dB louder than the speech.

Measured 2026-12-23 with the default large-v3-turbo q5_0 on a Linux CPU build:

| Language | Terms given to Whisper | Spoken terms written right | Terms nobody said | Error rate |
|---|---|---:|---:|---:|
| Japanese | None | 22 of 32 | 0 | 8.5% |
| Japanese | The list with the spoken terms | **30 of 32** | 0 | 7.6% |
| Japanese | Only unrelated terms | 21 of 32 | 0 | 8.4% |
| English | None | 17 of 36 | 0 | 9.5% |
| English | The list with the spoken terms | **26 of 36** | 0 | 6.9% |
| English | Only unrelated terms | 18 of 36 | 0 | 9.2% |

On harder audio the list helps too, and still no unrelated term appeared:

| Audio | Without terms | The spoken terms | Only unrelated terms | Terms nobody said |
|---|---:|---:|---:|---:|
| Japanese, `quiet` | 19 of 32 | **29 of 32** | 20 of 32 | 0 |
| Japanese, `voices` | 4 of 32 | **10 of 32** | 6 of 32 | 0 |
| English, `quiet` | 14 of 36 | **22 of 36** | 13 of 36 | 0 |

These numbers are from before [ADR-0068](../../docs/decisions/ADR-0068_Transcribe_a_part_again_that_lost_a_sentence.md).
The Japanese error rates include one sentence of 12 s that Whisper left out, with and without terms.

Measured again on 2026-12-24 with ADR-0068 and
[ADR-0069](../../docs/decisions/ADR-0069_Ask_Whisper_for_punctuation_in_Japanese_recordings_and_keep_it_from_skipping_speech.md),
where a sentence that asks for punctuation follows the terms:

| Terms given to Whisper, Japanese | Spoken terms written right | Terms nobody said | Error rate | Full stops (reference: 36) |
|---|---:|---:|---:|---:|
| None | 21 of 32 | 0 | 6.6% | 37 |
| The list with the spoken terms | **31 of 32** | 0 | 4.5% | 36 |
| Only unrelated terms | 21 of 32 | 0 | 5.7% | 36 |
| None, `quiet` | 19 of 32 | 0 | 9.3% | 36 |
| The list with the spoken terms, `quiet` | **29 of 32** | 0 | 7.6% | 36 |
| Only unrelated terms, `quiet` | 20 of 32 | 0 | 9.2% | 36 |

The list ends with a full stop, because Whisper copies the style of the text before the audio. While the
list just stopped, no Japanese recording had a full stop:

| Terms given to Whisper | Full stops, Japanese (reference: 36) | Full stops, English (reference: 40) |
|---|---:|---:|
| None | 24 | 44 |
| The list with the spoken terms, open at the end | 0 | 33 |
| The same list, closed by a full stop | 35 | 42 |

Live captions keep the open list. Their audio ends in the middle of a sentence, and with the closed
list Whisper made up the rest of one of five Japanese clips that were cut there.

### Names of participants

The participants of a recording go to Whisper after the terms from Settings (#481). Measured on 2026-12-27
without such terms, on sentences with names, joined as above. A list of six people who are not mentioned
stands for participants nobody talks about:

| Recording | Names given to Whisper | Spoken names written right | Names nobody said | Error rate |
|---|---|---:|---:|---:|
| English, 22 people from FLEURS | None | 11 of 22 | 0 | 9.0% |
| | Those spoken | **15 of 22** | 0 | 8.4% |
| | Six others | 12 of 22 | 0 | 9.6% |
| Japanese, 16 names from JSUT | None | 13 of 16 | 0 | 7.4% |
| | Those spoken | 13 of 16 | 0 | 6.5% |
| | Six others | 12 of 16 | 0 | 6.7% |
| Japanese, six common family names from Common Voice, said 59 times | None | 57 of 59 | 0 | 10.8% |
| | Full names of the same people | 57 of 59 | 0 | 10.6% |
| | Six others | 57 of 59 | 0 | 10.7% |

How to repeat it, with large-v3-turbo and greedy decoding as above:

- **English:** every FLEURS test sentence with one of the 22 names, one clip for each sentence, in one file.
  They are Huhne, Ed Davey, Norman Lamb, Erdoğan, Solanki, Pamela Ferguson, Kirchner, Oliver Sacks,
  Wong Kan Seng, Balasubramanian, Lantagne, Schwarzenegger, Cuomo, Layton, Martelly, Fisichella, Del Potro,
  Tendulkar, Dravid, Gourley, Jelinek and Mendoza.
- **JSUT:** the sentences with one of 沢田, 佐渡, 小島, 神田, 鳩山, 土井, 沼田, 舛添, 佐々木禎子,
  吉本, 磯野, 船田, 黒崎, 真由美, 亜由美, 美和子.
- **Common Voice:** Japanese sentences with 木村, 田中, 山田, 小林, 松井 or 林 before 「さん」, in three files, each
  with eight sentences without a name between them. The full names are 木村健一, 田中美咲, 山田大輔, 小林直子,
  松井翔太 and 林由紀. The last sentence of this section is from a list with 木邑健一, 田仲美咲 and 松居翔太
  in place of the first, second and fifth.
- **Six others:** 佐藤陽子, 渡辺誠, 高橋亮, 伊藤舞, 中村浩, 加藤恵, and in English Alice Johnson, Brian O'Connor,
  Priya Raman, Marcus Lee, Sofia Alvarez, Tom Becker.
- Join the clips with `terms.py`'s `join`, run `transcribe_cli` with `--terms <file>`, one name on each line, and
  count the names that are in the text.

The list helps where Whisper does not know the name. Japanese family names come out right without it. A
full name on the list did not turn a spoken family name into the full name. The spelling of the list is
followed in part: with 松居 on the list, 松井 was written so in 6 of 10 places.

## Lost sentences

Now and then Whisper leaves out a whole sentence of a long recording, and nothing in the transcript shows it
([ADR-0068](../../docs/decisions/ADR-0068_Transcribe_a_part_again_that_lost_a_sentence.md)). `lost.py`
joins the first clip of every FLEURS sentence into recordings of 20 sentences (3 to 5 minutes), as
`terms.py` does. A sentence counts as lost when no part of the transcript matches it with an error
rate of 50% or less.

```bash
python3 eval/stt/lost.py ja --models /path/to/models --output eval/stt/results/lost-ja
```

Measured 2026-12-24 with the default large-v3-turbo q5_0 on a Linux CPU build:

| Language | Version | Lost sentences | Error rate |
|---|---|---:|---:|
| Japanese | Before ADR-0068 | 7 of 320 | 7.8% |
| Japanese | With ADR-0068 | 0 of 320 | 5.6% |
| Japanese | With ADR-0068 and ADR-0069 | 0 of 320 | 5.5% |
| English, `--recordings 15` | Before and with ADR-0068 | 0 of 300 | 4.9% |
| English, `--recordings 8` | With ADR-0068 | 0 of 160 | 5.3% |
| English, `--recordings 8` | With ADR-0068 and ADR-0069 | 0 of 160 | 5.4% |

A repeat costs one more audio window. The 129 minutes, for which Whisper needs at least 207 windows, had 13
repeats. Six brought back the lost sentences. The other seven gained nothing and kept their first text.

[ADR-0069](../../docs/decisions/ADR-0069_Ask_Whisper_for_punctuation_in_Japanese_recordings_and_keep_it_from_skipping_speech.md)
keeps Whisper from skipping these sentences in the first place. The Japanese recordings then had six repeats, and
none of them was needed.

## Punctuation

Many Japanese recordings came back without a single full stop. Since ADR-0069 Whisper gets a sentence with
punctuation before every audio window. `lost.py` also counts the marks. On the 16 Japanese recordings:

| Version | 「。」, reference: 380 | 「、」, reference: 555 | Lines |
|---|---:|---:|---:|
| Before | 156 | 262 | 564 |
| With the sentence | **384** | 682 | 379 |

Before, three recordings had none of their 22 or 23 full stops. The error rate does not count
punctuation. Most lines are now one sentence: 332 of 379 have one full stop, at the end. Before, it was 140 of 564.

A line must still not hold the words of two people. No line did at the 304 changes of speaker in these recordings, before
or after. In two more recordings the next reader started 0.2 or 0.5 seconds after the last one. None of their
38 sentences was lost or shared a line with another one. Short replies such as 「はい」 are not in FLEURS and were not measured.

## Captions while recording

`live.py` checks what the user reads during a meeting
([ADR-0073](../../docs/decisions/ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)).
`build` puts FLEURS clips on two tracks like a conversation: both sides take turns, and about one turn
in five begins before the other side has finished. `--leak -22` lets the microphone hear the other side
22 dB quieter, as without headphones. The test `replay_a_conversation` plays both tracks at normal
speed into the real live worker. With a sidecar and a translation model, the captions are also
translated in the same ML slot, as in the app ([ADR-0080](../../docs/decisions/ADR-0080_Keep_the_translation_model_loaded_and_translate_waiting_captions_together.md)).

```bash
python3 eval/stt/download.py --limit 20
python3 eval/stt/live.py build ja eval/stt/results/live-ja
MOJIROKU_LIVE_MIC=$PWD/eval/stt/results/live-ja/mic.wav \
MOJIROKU_LIVE_SYSTEM=$PWD/eval/stt/results/live-ja/system.wav \
MOJIROKU_LIVE_LANGUAGE=ja \
MOJIROKU_LIVE_MODELS=/path/to/models \
MOJIROKU_LIVE_SIDECAR=/path/to/mojiroku-llm \
MOJIROKU_LIVE_TRANSLATION_MODEL=/path/to/models/translation-Qwen3.5-9B-Q4_K_M.gguf \
MOJIROKU_LIVE_OUTPUT=$PWD/eval/stt/results/live-ja/run.json \
cargo test --release -p mojiroku --lib replay_a_conversation -- --ignored
python3 eval/stt/live.py score eval/stt/results/live-ja eval/stt/results/live-ja/run.json
```

The score has the error rate of each side, the sentences that never appeared (lost, as in
[Lost sentences](#lost-sentences)), and how long after a word it was on the screen. The first two look at
the captions at the end: a line that was shown for a moment and then taken back does not count. With
translation, it also has how many of these captions got one, how long after the caption, and how long a turn
of the translation kept the captions waiting, with the loading of the model in the first one. After a failed
turn the app waits for the user, but the replay goes on with the next captions.

FLEURS has only sentences that somebody reads. A change of the live captions also needs a real conversation
with short replies: ADR-0073 names two public ones, and what the short encoder context did to them.

## Final transcript with the words of the captions

[ADR-0077](../../docs/decisions/ADR-0077_Add_words_to_the_final_transcript_that_only_the_live_captions_have.md)
adds words to the final transcript that only the live captions have. FLEURS cannot show what this is worth:
measure it on real conversations with a track for each side, such as the two public ones named there. Play a
conversation to the live worker with `replay_a_conversation` as above, then give its output to `meeting_cli`:

```bash
cargo build --release -p mojiroku-core --example meeting_cli
target/release/examples/meeting_cli mic.wav system.wav /path/to/models ja 0 default > final.json
target/release/examples/meeting_cli mic.wav system.wav /path/to/models ja 0 default --live run.json > combined.json
```

Compare each track with its own reference text. Together, two people who talk at once are in a different order each
time. Count once with all words and once without fillers and short replies, in Japanese by reading. In
IngCrowd/japanese-themed-dialogue, check first which speaker is on which track: in some recordings the
transcript has them the other way round. Keep the audio and all outputs out of Git.
