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
- **Since macOS 27.3 the user gives this permission by hand, and for all apps.** macOS shows no dialog
  any more, so "Allow" opens the list "System & App Protection Override" and the settings screen says
  what to do there. The user can also limit the permission to some apps ("Choose Apps"). On a Mac with
  27.3 every ⌘V was refused under that choice, without an error, although the older check said yes. So
  dictation asks for the permission for all apps and does not start recording without it.
- **Nothing is saved.** The audio stays in memory, and neither the audio nor the text goes to the
  database, a file or the log.
- Whisper turbo transcribes the whole recording after the release, with voice detection and the
  user's terms. The summary model on disk then takes out fillers and settles corrections. It runs
  in `mojiroku-llm --polish`, a mode that reads its instructions before the text arrives.
- **The app checks the model's text and does not trust it.** Only three things may be missing from
  it: a filler, a repeated word that is no number or name, and in "A, no wait, B" the A together with
  the "no wait".
- **A correction counts only between two words of the same kind:** two numbers with one unit, two
  days, two names, or two Japanese nouns with the same last kanji, such as 「東京駅」 and 「品川駅」. The
  A is one word, unless the B says the others again. So the "next" of "next Tuesday, no wait,
  Wednesday" cannot get lost, and 「メールではなく電話で」 stays whole.
- **A sentence that can also mean something else stays as it was spoken.** 「じゃない」 without a pause
  can describe the next word, as in 「本人じゃない人」. With "too" or 「も」 the B is one more, as in "Monday
  is fine, actually Tuesday is fine too".
- A word that is a filler only sometimes, such as 「なんか」 or "like", needs a pause on both sides.
- `checked_text` in `mojiroku-core` puts every other missing word back where it was said. A text with
  a word that was not said is thrown away, and the transcript is pasted as Whisper wrote it.
- The transcript is also pasted when no summary model is on the disk, or when the cleanup takes more
  than 10 seconds plus 50 ms for each character. Dictation does not download a model.
- **What the model made of its instructions is kept in the cache folder** (about 70 MB for each
  language with the 4B model). Reading them again would cost about 3 seconds for every dictation on
  an M3 with 16 GB. The file has nothing of a dictated text. It is made when dictation is turned on
  and when the language or the model changes. If the model is still too late for a text, it may
  finish this work after the paste. Before, it was stopped each time, and on that Mac the first
  three dictations all ran into the time limit.
- **Paste with ⌘V and put the clipboard back** after half a second. If another app came to the front
  in the meantime, the text stays on the clipboard and a notification says so. A password from a
  password manager is not put back, because the manager could no longer clear it.
- Dictation takes the permit for heavy work when the key goes down and does not wait for it. During a
  recording, a transcription or a summary it says why it cannot start. The model that reads its
  instructions for the next dictation holds the permit too, but it ends as soon as the user starts a
  dictation or a meeting.
- Without the microphone permission macOS records silence and reports no error. So dictation asks for it
  when it is turned on, and says so when it was refused.
- A Mac with 32 GB or more loads the summary model beside Whisper while the user speaks. A smaller
  Mac loads it after Whisper has left the memory.

## Alternatives

- **Type the text as key events:** it leaves the clipboard alone, but the input method of the app in
  front can take the keys and convert them again.
- **Write through the Accessibility API:** it needs no clipboard, but many apps, such as those built
  on web technology, do not offer their text field for writing.
- **No cleanup:** the text would arrive about two seconds earlier. Whisper drops some fillers by itself
  but keeps corrections.
- **Trust the model after better instructions:** the instructions were tuned on invented dictations,
  and Qwen3.5-4B still kept the wrong one of two names. The check costs no time.
- **Refuse every text that lacks a word:** it is as safe, but one lost "again" in a long dictation
  would bring all fillers back.
- **Keep the models in memory between dictations:** the text would come faster, but 4 to 8 GB would
  stay in use all day for a feature that is needed for a few seconds.

## Consequences

- The app gets a new dependency, `tauri-plugin-global-shortcut`, and direct use of AppKit for the
  clipboard and Core Graphics for ⌘V.
- Corrections between other words stay in the text as they were spoken, such as "the red car, no wait,
  the blue car". Lists of exceptions were tried first. Every new example needed another one, and
  each gap lost a word without anyone seeing it. `eval/dictation` has the numbers.
- On an M3 with 16 GB, seven seconds of speech took 1.8 seconds in Whisper, 0.7 to load the 9B model
  and 4.2 to clean up. About 3 of the 4.2 were the instructions. Now that they are kept, loading and
  cleaning up take 2.1 seconds together. The first dictation after a restart of the Mac takes
  longer, so its text may be pasted without cleanup.
- Dictation uses one language, the one chosen for transcription.
- On keyboard layouts that move the V key, such as Dvorak, pasting does not work, and the text is
  lost. This has to be fixed before the public beta (#253).
