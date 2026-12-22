# ADR-0059: Give Whisper a list of terms before every audio window

- Date: 2026-12-22
- Status: Accepted
- Amends: [ADR-0032](ADR-0032_Disable_rolling_Whisper_text_history.md)

## Context

Names, product names and jargon are often written wrongly. Whisper can be given a
text prompt that makes such words more likely (Issue #188). ADR-0032 set
`n_max_text_ctx` to 0 so that decoded text never reaches a later window; that also
drops any prompt. The terms must reach every window without bringing decoded text back.

In the bundled `vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp`, with
`carry_initial_prompt`, `whisper_full_with_state` keeps the prompt in its own buffer
(`prompt_past0`) and puts it before every window. Decoded text (`prompt_past1`) only gets
the budget that is left: `max_prompt_ctx - n_take0 - 1`, where `max_prompt_ctx` is
`min(n_max_text_ctx, whisper_n_text_ctx / 2)`. Without `carry_initial_prompt`, the
prompt goes into the decoded-text buffer and is pushed out by decoded text.

`whisper-rs` 0.16 has no setter for `carry_initial_prompt`, and the field of
`FullParams` that holds the C struct is private.

## Decision

- Change the default in the vendored `whisper_full_default_params` from `false` to
  `true`. That is the only line changed in `vendor/`. Without prompt tokens and with
  `n_max_text_ctx = 0` the flag changes nothing, so a transcription without terms
  decodes exactly as before.
- `mojiroku-core` joins the terms with 「、」 for Japanese and `, ` for English, in the
  order given, after removing control characters. Whole terms are taken from the top
  while the text has at most 223 tokens (`whisper_n_text_ctx / 2 - 1`); a term is never
  cut in half, and whisper.cpp never has to shorten the prompt itself.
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
- The prompt is used only while the temperature is below the history cutoff (0.5);
  fallback decoding at a higher temperature sees no terms.
- A whisper.cpp update must keep this one changed default.
- Nothing in the app passes terms yet. The setting, the job snapshot and live captions
  are the next parts of Issue #188; how much more often terms are recognised is
  measured last, with the full model.
