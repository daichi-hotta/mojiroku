# ADR-0065: Dictate into other apps with the models of the minutes

- Date: 2026-12-23
- Status: Accepted
- Related: [ADR-0007](ADR-0007_要約llamaを別バイナリsidecarに分離.md),
  [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md),
  [ADR-0037](ADR-0037_Optional_local_live_translation.md),
  [ADR-0059](ADR-0059_Give_Whisper_a_list_of_terms_before_every_audio_window.md)

## Context

Aqua Voice and Wispr Flow type what a user says into any app, without the "um" and with
punctuation. Both send the speech to their servers. mojiroku already has a microphone, Whisper, the
user's terms and a local language model on the Mac, so it can do this offline.

Two things are new. The text goes into an app that mojiroku does not control, and it goes there
without anyone reading it first. A wrong word in the minutes can be corrected later. A wrong name
or day in a chat message may already be sent.

## Decision

- **Hold a shortcut, speak, release.** The text is pasted at the cursor of the app in front. The
  default is ⌃⇧Space, and Settings offers two others. ⌃Space and ⌃⌥Space switch the input source of
  macOS, and fn belongs to macOS or to other dictation apps.
- **Off by default.** Pasting needs the Accessibility permission, which lets an app control other
  apps. Nobody is asked for it before they turn dictation on.
- **Nothing is saved.** The audio stays in memory, and neither the audio nor the text goes to the
  database, a file or the log.
- Whisper turbo transcribes the whole recording after the release, with voice detection and the
  user's terms. The summary model on disk then takes out fillers and settles corrections. It runs
  in `mojiroku-llm --polish`, a mode that reads its instructions before the text arrives.
- **The app checks the model's text and does not trust it.** `accept_cleaned` in `mojiroku-core`
  accepts a text only if every word of it was spoken, in that order. A longer text must keep at least
  half of its words. After "A, no wait, B" the text must keep B, and in Japanese it must drop A.
  Any other text is thrown away, and the transcript is pasted as Whisper wrote it.
- The transcript is also pasted when no summary model is on the disk, or when it needs more than 20
  seconds. Dictation does not download a model.
- **Paste with ⌘V and put the clipboard back** after half a second. If another app came to the front
  in the meantime, the text stays on the clipboard and a notification says so.
- Dictation takes the permit for heavy work when the key goes down and does not wait for it. During a
  recording, a transcription or a summary it says why it cannot start.
- A Mac with 32 GB or more loads the summary model beside Whisper while the user speaks. A smaller
  Mac loads it after Whisper has left the memory.

## Alternatives

- **Type the text as key events:** it leaves the clipboard alone, but the input method of the app in
  front can take the keys and convert them again.
- **Write through the Accessibility API:** it needs no clipboard, but many apps, such as those built
  on web technology, do not offer their text field for writing.
- **No cleanup:** the text would arrive about a second earlier. Whisper drops some fillers by itself
  but keeps corrections.
- **Trust the model after better instructions:** the instructions were tuned on invented dictations,
  and Qwen3.5-4B still kept the wrong one of two names. The check costs no time.
- **Keep the models in memory between dictations:** the text would come faster, but 4 to 8 GB would
  stay in use all day for a feature that is needed for a few seconds.

## Consequences

- The app gets a new dependency, `tauri-plugin-global-shortcut`, and direct use of AppKit for the
  clipboard and Core Graphics for ⌘V.
- Some corrections stay in the text as they were spoken, because a refused text is not cleaned at
  all. `eval/dictation` has the numbers.
- The time from release to text is not measured on a Mac yet. We estimate two seconds for a short
  sentence on an M4 Max, from the times of Whisper and of live translation. A smaller Mac and a first
  use after a while take longer, because the model has to be loaded.
- Dictation uses one language, the one chosen for transcription.
- On keyboard layouts that move the V key, such as Dvorak, pasting does not work.
