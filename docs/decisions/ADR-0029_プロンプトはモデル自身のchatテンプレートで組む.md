# 0029. Build prompts from each model's own chat template

- Status: Accepted
- Date: 2026-08-25

See [ADR-0007](./ADR-0007_要約llamaを別バイナリsidecarに分離.md) (sidecar), Issue #4 (model evaluation) and Issue #30 (hardware tiers).

## Context

The summary sidecar in `crates/mojiroku-llm` hardcoded Qwen2.5 ChatML.

```
<|im_start|>system\n…<|im_end|>\n<|im_start|>user\n{body}<|im_end|>\n<|im_start|>assistant\n
```

This worked with Qwen. Issue #4 compared 11 models across four tasks in 154
generations. Each of six Qwen models leaked control tokens in 0/14 runs. Other
models leaked them frequently.

| Model | Runs with leaked tokens |
|---|---|
| gemma-12b | 9/14 |
| Phi | 9/14 |
| sarashina | 8/14 |
| gemma-4b | 6/14 |
| Llama | 2/14 |

Gemma, Llama and Phi treat `<|im_end|>` as ordinary text. When they imitate it,
`is_eog_token` never fires and generation continues. Many results therefore measured
prompt compatibility. This prevented fair comparisons of Japanese quality and
hardware-specific model choices.

## Decision

Read `tokenizer.chat_template` from GGUF and apply `llama_chat_apply_template`.
Tokenize with `parse_special = true` to recognize special tokens in the template.
Keep `is_eog_token` to stop at the model's own end marker.

- If the model rejects the system role, as Gemma does, prepend it to the user
  message and retry to retain language instructions.
- Fall back to the original ChatML for older conversions without a template.
- First tokenize without adding BOS. If the first token is not BOS, follow the
  model setting when adding it. Some templates supply BOS text while others
  rely on tokenization.
- Measure overhead by rendering an empty body. Trim content before applying
  the template because prefix and suffix lengths vary.
- Keep `--no-think` by appending an empty think block after rendering. This limits
  Qwen3's default reasoning output. Other families gain nothing from it.

## Verification

Old and new Qwen2.5-7B binaries gave identical results on five recordings.
The embedded template matched the handwritten ChatML.

| Model | Before | After |
|---|---|---|
| gemma-3-4b | Only `---` | Normal response |
| Llama-3.2-3B | Control tokens leaked | No leaks |
| Phi-4-mini | Control tokens leaked | No leaks |
| sarashina2.2-3b | Control tokens leaked | No leaks |

Gemma lacked BOS even though its template was correct. `MOJIROKU_LLM_DEBUG=1`
prints the assembled prompt to stderr to diagnose such problems.

## Consequences

Repeat model comparisons with native templates. llama.cpp implements a subset of
Jinja, so inspect complex templates when needed. The current instructions were
tuned for Qwen2.5 in Issue #4. Other models may need their own tuning.

Default selection belongs to Issues #4 and #30. This change covers local summary
inference only. Cloud BYOK, Whisper transcription and sherpa-onnx diarization are
outside its scope.
