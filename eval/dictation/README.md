# Dictation cleanup evaluation

Shows what dictation (ADR-0065) would type for 29 invented dictations, 20 in Japanese and 9 in
English. It runs the app's own model, instructions and check, but starts from text. It says nothing
about Whisper or about the time on a Mac.

```bash
cargo build --release -p mojiroku-llm
cargo build --release -p mojiroku-core --example dictation_check_cli
python3 eval/dictation/run.py /path/to/Qwen3.5-9B-Q4_K_M.gguf
```

Run it with both models after a change to `polish_ja.txt`, `polish_en.txt` or `accept_cleaned`,
because an instruction that helps one model can hurt the other. A line with `LOST` means that a name,
a number or a day is missing or wrong, and the run fails. Every text in `cases.json` is invented. Do
not add a real dictation.

## Results on 2026-12-23

| Result | Qwen3.5-9B | Qwen3.5-4B |
|---|---|---|
| Lost or changed a name, number or day | 0 of 29 | 0 of 29 |
| Refused by the check, typed as spoken | 0 | 2 |
| Accepted with a correction left as spoken | 2 | 2 |
| Accepted with a filler left | 1 | 0 |

The check stopped two texts of the 4B model. It wrote 「田中さん、中田さんに送っといて。」 for
「田中さん、いや中田さんに送っといて」, which sends the message to both people. For "tell John I mean
Jane that the the build is broken" it wrote "Tell John that Jane said the build is broken."

Most of these texts were also used while the instructions were written, so new dictations will do
somewhat worse.
