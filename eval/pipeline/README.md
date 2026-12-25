# Pipeline E2E check (CI)

The `pipeline` job in `.github/workflows/ci.yml` runs the real file pipeline in `build` and `full` modes. It covers audio decode, Silero VAD, Whisper, speaker separation, the summary prompt, and the
`mojiroku-llm` sidecar. It catches a pipeline that stops returning text, returns segment times
out of order, hallucinates on silence (ADR-0031), or loses accuracy badly. It is not a quality
benchmark: the models are small, and quality on real meetings stays a manual check.

`check.py` fails the job when any of these happens:

| Input | Fails when |
|---|---|
| 3 Japanese and 3 English FLEURS clips, joined per language with 1 s pauses | No segments, a segment ends before it starts or starts before the previous one, no speaker label, or the error rate is over the limit |
| The Japanese clips again, with a list of terms (ADR-0059) | The same, or the log has no `stt terms: using 4 of 4 terms` line, so Whisper did not get the terms |
| 30 s of digital silence, without and with the terms | Any segment comes back |
| English summary prompt from `summarize::build_prompt` | `mojiroku-llm` exits with an error or prints nothing |
| 4 lines (quotes, a line break, an empty line, Japanese) for `--translate-lines` (Issue #363) | The exit code is not 0, or the answers are not one per line in input order. Translation quality and errors are not checked |
| 2 turns (9 captions, 1 caption) for `--translate-live` (ADR-0080) | The exit code is not 0, or a turn has not one answer per caption. Translation quality and errors are not checked |

The error-rate limits are the `--max-cer-ja` and `--max-wer-en` arguments in the workflow:
CER 0.25 and WER 0.35. The first passing CI run measured CER 0.153 and WER 0.236
([run 49071557332](https://github.com/daichi-hotta/mojiroku/actions/runs/49071557332), 2026-12-13),
so each limit sits about 10 points above it. With terms, the Japanese clips measured CER 0.163
([run 51030842443](https://github.com/daichi-hotta/mojiroku/actions/runs/51030842443), 2026-12-22);
no term is spoken in them, so this shows only that the terms do little harm. Small changes in decoding stay under the limit, and a
pipeline that drops or garbles a clip goes over it. Re-measure and move both numbers together
when the model or the clips change. Japanese uses CER and English uses WER, scored by `eval/stt/metrics.py`.

On develop PRs that change the evaluator, human-started manual runs, weekly runs and
PRs to main, `fetch_summary_models` uses the app catalog
to fetch both default model tiers. `production_summary.py` feeds each the same Japanese and
English minutes prompts, checks for Japanese text (ja), leaked control tokens and truncation,
checks that the minutes keep 決まったこと / やること / 話の流れ (Decisions / To-dos / Flow) in
that order with every flow item starting with `mm:ss` (Issue #222), and records timings. Then it
runs `eval/summary/run.py --quick`, which counts wrong and missing facts in minutes, answers and
translations of invented meetings ([README](../summary/README.md)). Those counts are reported and never
fail the job.

## Run locally

```bash
python3 eval/stt/download.py --limit 3 --cache /tmp/fleurs
python3 eval/pipeline/fetch_models.py /tmp/pipeline-models
cargo build --release --locked -p mojiroku-core --example transcribe_diarize_cli
cargo build --release --locked -p mojiroku-llm
python3 eval/pipeline/check.py --manifest /tmp/fleurs/fleurs-test-3.json \
  --models /tmp/pipeline-models --cli target/release/examples/transcribe_diarize_cli \
  --llm target/release/mojiroku-llm --max-cer-ja 0.25 --max-wer-en 0.35 --work /tmp/pipeline-run
```

On Linux, set `SHERPA_ONNX_LIB_DIR` to the `lib/` folder of the sherpa-onnx shared-library
archive and add the same folder to `LD_LIBRARY_PATH` (`scripts/ci/fetch-sherpa-onnx.sh` shows
which archive). The first run also downloads the app's VAD and speaker-separation models into the models folder.

## Data and model licenses

Every file below may be downloaded and used in CI under its license. None of them is stored in
this repository; CI downloads them from the pinned sources and caches them.

| File | Source (pinned) | License |
|---|---|---|
| FLEURS `ja_jp` and `en_us` test clips | `google/fleurs` revision `70bb2e8`, hashes in `eval/stt/download.py` | CC BY 4.0, by the FLEURS authors ([paper](https://arxiv.org/abs/2205.12446)) |
| `ggml-base.bin` (Whisper base) | `ggerganov/whisper.cpp` revision `5359861`, hash in `fetch_models.py` | MIT (OpenAI Whisper weights, ggml conversion by whisper.cpp) |
| `qwen2.5-0.5b-instruct-q4_k_m.gguf` | `Qwen/Qwen2.5-0.5B-Instruct-GGUF` revision `df5bf01`, hash in `fetch_models.py` | Apache-2.0 |
| `ggml-silero-v5.1.2.bin` (VAD) | App download, `ggml-org/whisper-vad`, hash in `crates/mojiroku-core/src/models/mod.rs` | MIT |
| `sherpa-pyannote-segmentation-3-0.onnx` | App download, k2-fsa/sherpa-onnx release, hash in the same file | MIT (pyannote segmentation-3.0) |
| `nemo_titanet_large.onnx` | App download, k2-fsa/sherpa-onnx release, hash in the same file | CC BY 4.0 (NVIDIA TitaNet-Large) |
