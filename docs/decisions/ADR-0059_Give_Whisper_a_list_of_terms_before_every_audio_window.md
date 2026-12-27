# ADR-0059: Give Whisper a list of terms before every audio window

- Date: 2026-12-22
- Status: Accepted (in Japanese recordings a punctuated sentence follows the list since [ADR-0069](ADR-0069_Ask_Whisper_for_punctuation_in_Japanese_recordings_and_keep_it_from_skipping_speech.md))
- Amends: [ADR-0032](ADR-0032_Disable_rolling_Whisper_text_history.md)

## Context

Names, product names and jargon are often written wrongly. Whisper can be given a
text prompt that makes such words more likely (Issue #188). ADR-0032 set
`n_max_text_ctx` to 0 so that decoded text never reaches a later window; that also
drops any prompt. The terms must reach later windows too, without bringing decoded text back.

In the bundled `vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp`, with
`carry_initial_prompt`, `whisper_full_with_state` keeps the prompt in its own buffer
(`prompt_past0`) and puts it before each window (two exceptions are under Consequences).
Decoded text (`prompt_past1`) only gets the budget that is left:
`max_prompt_ctx - n_take0 - 1`, where `max_prompt_ctx` is
`min(n_max_text_ctx, whisper_n_text_ctx / 2)`. Without `carry_initial_prompt`, the
prompt goes into the decoded-text buffer and is pushed out by decoded text.

`whisper-rs` 0.16 has no setter for `carry_initial_prompt`, and the field of
`FullParams` that holds the C struct is private.

## Decision

- Change the default in the vendored `whisper_full_default_params` from `false` to
  `true`. Without prompt tokens and with `n_max_text_ctx = 0` the flag changes nothing, so
  a transcription without terms decodes exactly as before.
- Make the vendored `build.rs` pick up changed sources. It copied `whisper.cpp` into the
  build folder only once, so an existing `target/`, as in the CI cache, kept the old default.
  It now makes the copy equal to the sources, removed files included.
  With the old default the terms would share their budget with decoded text and break
  ADR-0032, so a unit test pins the flag.
- `mojiroku-core` joins the terms with 「、」 for Japanese and `, ` for English, in the
  order given, after turning tabs and line breaks into spaces. Terms are taken from the top,
  and one that would take the text over 223 tokens (`whisper_n_text_ctx / 2 - 1`) is left
  out whole, so whisper.cpp never has to shorten the prompt itself. For recordings of 30
  seconds or more, a log line says how many terms were used.
- Each term is tokenized alone, and one of more than 223 characters is left out before that.
  The time of whisper.cpp's tokenizer grows faster than the length of a Japanese text. A copy
  of it with a made-up vocabulary took 8 ms for 100 terms this way, and 421 ms when the
  joined text was tokenized again for each term.
- In a file or a finished recording, a full stop closes the list (since 2026-12-23): 「。」 for
  Japanese, `.` for English. Whisper copies the style of the text before the audio. After a list that
  just stops, it wrote no full stop at all in Japanese recordings of four minutes. The full stop
  counts towards the 223 tokens. Live captions keep the open list: their audio ends in the middle
  of a sentence, and with the closed list Whisper once made up the rest of it.
- The tokens go in through `FullParams::set_tokens`, and `n_max_text_ctx` is the number
  of tokens + 1. The budget left for decoded text is then `(n + 1) - n - 1 = 0`, so
  decoded text still cannot reach a later window, as ADR-0032 requires.
- `WhisperContext::tokenize` gets a `max_tokens` of the UTF-8 byte length + 1. With a
  smaller value whisper.cpp returns a negative count that `whisper-rs` 0.16 does not check.

## Alternatives

- **`set_initial_prompt` without the flag:** the prompt enters the decoded-text buffer;
  with `n_max_text_ctx = 0` it is never used, and with a larger budget decoded text
  comes back.
- **Patch `whisper-rs` or write to the private field through a raw pointer:** a second
  vendored crate, or unsafe layout assumptions, for one boolean.
- **Fix the spelling after transcription:** cannot recover a word Whisper heard as
  something else, and may replace correct words.

## Consequences

- A prompt can make Whisper write a term that nobody said, especially in quiet or
  unclear audio. Digital silence still gives no text, because VAD skips Whisper
  (ADR-0031); `eval/pipeline/check.py` runs the silence clip and the Japanese clip again
  with terms to check that, and that the error rate stays under the same limit.
- Two kinds of window see no terms. Fallback decoding at a temperature of 0.5 or higher
  uses no prompt. When at most 5 seconds are left after the first window, whisper.cpp clears
  the prompt, because it tends to make the decoder repeat itself on a short rest. Both are
  kept as they are.
- A whisper.cpp update must keep the changed default and the change in `build.rs`.
- The app passes the terms of Settings › AI models › Terms to every new transcription
  and to live captions. The list holds at most 100 terms of 50 characters each; a longer
  list written into `settings.json` by hand loses on load its empty terms, its repeats and any term
  over 50 characters, and then keeps its first 100 terms. A job keeps the terms
  from the moment it was queued, so a later change applies only to jobs queued after it.
- The participants of a recording come after these terms (#481), so a long list of guests never takes the
  place of a term that the user registered. Names that do not fit are left out. The names are read when the
  job runs, so those entered during the meeting count. Live captions do not get them. The numbers are in
  [`eval/stt/README.md`](../../eval/stt/README.md#names-of-participants).
- With the default model, more of the spoken terms are written right, and no unrelated term
  appeared. The numbers and how to repeat them are in
  [`eval/stt/README.md`](../../eval/stt/README.md#registered-terms).
