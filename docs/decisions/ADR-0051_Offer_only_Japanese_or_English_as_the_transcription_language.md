# ADR-0051: Offer only Japanese or English as the transcription language

- Date: 2026-12-19
- Status: Accepted
- Amended by: [ADR-0061](ADR-0061_Transcribe_each_part_of_a_meeting_in_the_language_chosen_at_that_time.md)
  (a meeting whose language was switched)
- Related: [#195](https://github.com/daichi-hotta/mojiroku/issues/195), [#75](https://github.com/daichi-hotta/mojiroku/issues/75),
  ADR-0036 (mixed mode), ADR-0039 (detection limited to Japanese and English)

## Context

Settings offered four transcription languages: Auto (Japanese / English), Japanese and
English mixed (ADR-0036), Japanese, and English. Auto was the default (Issue #66).

On 2026-12-18 the owner reported that Auto and mixed give clearly worse transcripts than a
fixed language. For offline jobs Auto detects the language once, from the first 30 s, and
applies it to the whole recording or track; live preview detects on every call. ADR-0039
limited the choice to Japanese and English, but one wrong guess still turns the whole
transcript into the other language. Mixed mode repeats the detection at every speech pause, so it has more
chances to guess wrong. A fixed language makes accuracy predictable.

## Decision

- Settings offers two transcription languages: Japanese and English.
- `Settings::effective_transcribe_language` always returns `"ja"` or `"en"`. An unset,
  `"auto"`, `"mixed"` or unknown value follows the app language (`effective_language`).
  Every route snapshots that value: live preview at meeting start, and `jobs.params.stt_lang`
  for mic, meeting tracks, file import and re-transcription. New jobs never carry `None` or
  `"mixed"`.
- `settings::load` rewrites any saved value other than `"ja"` / `"en"` (`""`, `"auto"`,
  `"mixed"`, a hand-edited value) to the app language, so Settings shows the language that
  is used. The next save keeps the rewritten value, so from then on the transcription
  language is a fixed choice and no longer follows later app-language changes. While the
  app language is still unset (before the first launch resolves it from the OS) the value
  is left unchanged; it is still resolved through `effective_language` (`"ja"`) when used,
  and Settings shows the same fallback rather than the OS locale.
- **Core keeps the Auto and mixed-mode code.** Jobs queued by an older version with
  `stt_lang: None` or `"mixed"` run to the end exactly as they were queued, rather than
  being reinterpreted. The app sends nothing new to that code. The eval tools
  (the `transcribe_cli` and `meeting_cli` examples of mojiroku-core, used by `eval/stt/mixed.py` and
  `check_languages.py`) still pass `auto` and `mixed`, so removing it once old queues are
  gone also means retiring or rewriting those scripts. Re-transcribing such a recording takes a fresh
  snapshot, so it uses the fixed language.

## Alternatives considered

- **Map old queued jobs to the app language in core.** Simpler core, but it changes the
  language of work the user already queued, and the job snapshot exists precisely so
  that later settings changes do not affect queued jobs.
- **Keep Auto as an advanced option.** It keeps the failure mode the report is about;
  there is no measured case where it beats the correct fixed language.

## Consequences

- A meeting in two languages is transcribed in the chosen one; the other language's
  speech may come out translated or degraded. Switching languages during a meeting is a
  separate issue.
- Live translation (ADR-0037/0038) no longer gets the spoken language from detection. Its
  target defaults to the app language, and so does the transcription language, so with
  default settings a meeting in the other language is transcribed in the app language and
  then "translated" into the same language. The user has to set the transcription language
  to the meeting's language before starting. Live preview keeps the language read at
  meeting start; the final transcription job reads Settings again when the meeting stops
  (`jobs::snapshot_params`), so a change during the meeting reaches only the final
  transcript. Issue #197 is to make both follow the moment of the change.
  The meeting screen warns when the meeting's transcription
  language (read at start) equals the translation target, and the Settings description says
  to match the transcription language to the meeting. It only warns: the user's choice is
  kept, and the transcription language is not derived from the translation target
  (decided by the owner on 2026-12-19).
- The `autoJaEn`, `mixed` and `mixedDesc` UI strings are removed.
