# Dictation cleanup evaluation

Shows what dictation (ADR-0065) would type for 29 invented dictations, 20 in Japanese and 9 in
English. It runs the app's own model, instructions and check, but starts from text. It says nothing
about Whisper or about the time on a Mac.

```bash
cargo build --release -p mojiroku-llm
cargo build --release -p mojiroku-core --example dictation_check_cli
python3 eval/dictation/run.py /path/to/Qwen3.5-9B-Q4_K_M.gguf
```

Run it with both models after a change to `polish_ja.txt`, `polish_en.txt` or `checked_text`,
because an instruction that helps one model can hurt the other. A line with `LOST` means that a name,
a number or a day is missing, or that a wrong one reads as meant, and the run fails. Every text in `cases.json` is invented. Do
not add a real dictation.

## Results on 2026-12-23

The counts are the last line that `run.py` prints. A refused text can also count in the rows below it.

| Result | Name in the output | Qwen3.5-9B | Qwen3.5-4B |
|---|---|---|---|
| Lost a name, number or day, or kept a wrong one | `lost` | 0 of 29 | 0 of 29 |
| Refused, typed as spoken | `refused` | 0 | 1 |
| Typed with a missing word put back | `put_back` | 1 | 3 |
| Typed with a correction left as spoken | `as_spoken` | 2 | 4 |
| Typed with a filler left | `left` | 1 | 1 |

Two texts of the 4B model would have been wrong without the check. It wrote
「田中さん、中田さんに送っといて。」 for 「田中さん、いや中田さんに送っといて」, which sends the message
to both people, so the 「いや」 was put back. For "tell John I mean Jane that the the build is broken"
it wrote "Tell John that Jane said the build is broken.", which was refused.

Most of these texts were also used while the instructions were written, so new dictations will do
somewhat worse.
