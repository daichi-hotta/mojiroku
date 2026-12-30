# ADR-0065: Dictate into other apps without a language model

- Date: 2026-12-23
- Status: Accepted
- Related: [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md),
  [ADR-0059](ADR-0059_Give_Whisper_a_list_of_terms_before_every_audio_window.md)

## Context

Aqua Voice and Wispr Flow type what a user says into any app, without the "um" and with
punctuation. Both send the speech to their servers. mojiroku already has a microphone, Whisper and the
user's terms on the Mac, so it can do this offline.

Two things are new. The text goes into an app that mojiroku does not control, and it goes there
without anyone reading it first. A wrong word in the minutes can be corrected later. A wrong name
or day in a chat message may already be sent.

The first version cleaned the text up with the summary model. In a trial on an M3 with 16 GB, a phrase
of a few words then took more than 8 seconds, because the 9B model was read from the disk each time
(2 to 8 seconds). The model could also lose a name, so a check put back every word that it was not
allowed to leave out. The check knew what may go, and the model only chose from that.

## Decision

- **Hold a key, speak, release.** The text is pasted at the cursor of the app in front. The default is
  the right ⌘. Every Mac keyboard has it, and people usually type shortcuts with the left one. Settings
  also offers the right ⌥, fn and three combinations. Users can press their own: a combination with
  ⌃, ⌥ or ⇧⌘, or a function key. Others type a letter or belong to the app in front, so they are
  refused with a message that says so.
- **Two taps keep recording without the key.** Holding a key is good for a sentence and tiring for a
  long text. Two taps within half a second start a recording that goes on until the next tap. If the
  second press is held, it is a normal dictation. A third tap within half a second throws the recording
  away. The text goes into the app that is in front at the last tap, so the user can change apps, type
  and click while they speak. A press together with another key, such as ⌘C with the right ⌘, is no
  tap. Wispr Flow works the same way. There is no setting for it, and Esc does not cancel, because for
  that mojiroku would have to follow one more key in all apps.
- **A tap takes up to 0.35 seconds.** In a trial on a Mac, 5 of 19 short presses on fn took longer
  than the 0.2 seconds after which a held key starts to record. So a press that looks held may still
  turn out to be a tap, and the display then says "Listening" for a moment.
- **Such a recording ends by itself after 20 minutes,** and the display says so a minute before. A held
  key still has 5 minutes. A recording also ends when the screen is locked, after the Mac slept, and
  when a meeting or microphone recording starts. Its text then goes to the clipboard, never into the
  lock screen. macOS has no public way to ask whether the screen is locked, so this relies on the entry
  `CGSSessionScreenIsLocked` of the session, which has no documentation. While the recording goes on
  without the key, the screen stays on, because otherwise it would go dark and lock while the user only
  speaks.
- **A single key is followed with event monitors of AppKit,** because the global shortcuts of macOS need
  a second key. They need only the permission that pasting needs, and they see the modifier keys and no
  others. Nothing is typed after a press of less than 0.35 seconds. Another key within the first second throws the
  recording away, so that ⌘C with the right ⌘ stays ⌘C. macOS is only asked how long ago a key was
  pressed, not which one. That also covers ⌘Tab and ⌘Space, which macOS passes on to no app.
- **fn also does what macOS has set for it,** such as changing the input source. An app cannot prevent
  that, so the settings screen says how to turn it off. Two settings matter: what the key does, and the
  shortcut of macOS's own dictation. In a trial the key was set to do nothing, and a double press still
  started both dictations at the same time. fn is still offered, because users of Aqua
  Voice and Wispr Flow know it as the key for dictation.
- **The display comes with the key press and does not wait for the microphone.** At first dictation
  waited 0.2 seconds, opened the microphone, and then faded the display in over 0.18 seconds. In 30
  recordings on a MacBook Pro with M3, the built-in microphone took 0.1 seconds to open, so the display
  was fully there only after half a second. With fn it now takes 0.1 seconds. In 12 dictations on the
  same Mac, the first picture was drawn 6 ms after the press (median, 22 ms at most), and the fade
  takes the rest. Until sound arrives from the microphone the landscape is flat and dark, and a light
  runs over it. Then it brightens, and the word "Listening" and the sound follow. After one second of
  pure silence dictation goes on anyway, because the microphone may be muted.
- **How soon the microphone opens depends on the key.** With fn it opens at the press. A slip on fn, or
  fn with an arrow key, shows the display for a moment and plays no sound. While a message is on the
  screen it changes nothing. With the right ⌘ and ⌥ nothing happens for 0.2 seconds, because they
  belong to many shortcuts. A Bluetooth microphone also waits for these 0.2 seconds with fn, because
  opening it changes the sound of the headphones.
- **Off by default.** Pasting needs the Accessibility permission, which lets an app control other
  apps. Nobody is asked for it before they turn dictation on.
- **Since macOS 27.3 the user gives this permission by hand, and for all apps.** macOS shows no dialog
  any more, so mojiroku opens the list "System & App Protection Override". A moving picture shows the
  nine clicks: on the dictation page before, and then in a small window beside System Settings. The user
  can also limit the permission to some apps ("Choose Apps"). On a Mac with 27.3 every ⌘V was refused
  under that choice, without an error, although the older check said yes. So dictation asks for the
  permission for all apps and does not start recording without it.
  - The picture is our own drawing with the words of macOS, in the language of macOS if that is Japanese
    or English, and otherwise in English. A film would need one for each language and appearance, and
    would show somebody's Mac.
  - macOS does not tell where the user is in the list. The window shows all steps again and again, moves
    with System Settings, hides while another app is in front, and leaves the keyboard to System Settings,
    also after a click. It finds System Settings in the list of windows, which needs no permission.
  - Five times a second mojiroku looks whether macOS allows it. Then the window closes and the page
    offers a first try.
- **The text and the audio go into a history on this Mac,** which the user can turn off
  ([ADR-0072](ADR-0072_Keep_a_history_of_dictations_in_a_database_of_its_own.md)). The first version saved
  nothing. The log still holds neither.
- Whisper turbo transcribes the recording with voice detection and the user's terms. It continues in
  the style of the text before the audio, so for a dictation this text ends with a punctuated sentence.
  On 40 FLEURS clips, 20 for each language, this lost nothing. Without the voice detection, though,
  Whisper dropped everything that was said in one clip. So a transcript that is far too short for the
  audio or repeats itself is made again without that text.
- **A part of that text in the transcript also means "again".** For 3 of 20 Japanese clips of two seconds
  Whisper wrote 「次の文章は、」 or 「詳しくは、句読点を付けます。」. Eight letters in a row count (18 in English),
  or four (9) at the start if they are half of the segment. In Japanese a line with 「読点」 also counts
  if nine of ten of its letters stand in that text in the same order (added 2026-12-28 for
  「次の文章は、読点を付けます。」). If nothing else came back for less than a
  second of speech, it was a cough: without the text Whisper would make up a "Thank you." for it
  ([ADR-0031](ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md)).
- **Whisper runs once before the first dictation** (added 2026-12-30, `src-tauri/src/first_use.rs`). macOS
  compiles its programs for the graphics chip when a new app uses them first. On the M3 that took 8.7
  seconds, so the first dictation took 10 seconds and the later ones 2. The app now runs Whisper on
  made-up sound 15 seconds after its start, once for each version, and after the download of the model, as
  on Windows ([ADR-0084](ADR-0084_Build_mojiroku_for_Windows_without_dictation_first.md)). A dictation that
  comes meanwhile records and waits for it. Whether an update without a new bundle ID makes macOS compile
  again is not known. If not, this costs a few seconds in the background. The first dictation after an
  update of macOS can still be slow.
- **Whisper encodes 10 seconds for a short text.** It always encodes 30 seconds, also for one word. For
  up to 8 seconds of speech a window of 10 seconds takes 0.4 instead of 1.5 seconds on the M3, and lost
  nothing in 29 recordings cut from FLEURS. A window that ends 2 or 5 seconds after the speech is
  faster still, but Whisper then repeated whole sentences. If Whisper does not believe its own text (mean
  log probability below -1), the dictation is transcribed again with 30 seconds. That happened to 7 of
  120 clips from conversations ([ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)).
  "At the呀elgame price point" became "At the budget that we're looking at, and at the price point".
- **A long text is transcribed while the user speaks.** As soon as 8 seconds are waiting, everything up
  to the last pause of 0.7 seconds is transcribed, and at the release only the rest is left. Without
  such a pause the text waits, but after a minute it is cut in the longest pause there was, or at the
  quietest moment if there was none, such as with music in the background. So no more than about a
  minute is left at the end. The audio of what is transcribed leaves the memory, unless the history
  keeps it (ADR-0072). Whisper stays in it until the end.
- **The text is cleaned up by rule, without a language model.** `tidy_text` in `mojiroku-core` takes out
  three things: a filler, a word that was started twice, and in "A, no wait, B" the A together with the
  "no wait".
- **A correction counts only between two words of the same kind:** two numbers with one unit, two
  days, two names, or two Japanese nouns with the same last kanji, such as 「東京駅」 and 「品川駅」. The
  A is one word, unless the B says the others again. So the "next" of "next Tuesday, no wait,
  Wednesday" cannot get lost.
- **A sentence that can also mean something else stays as it was spoken:**
  - In Japanese a correction needs a pause after the A. 「本人じゃない人」 and 「メールではなく電話で」 have none.
    「違う」 also needs one after it, because 「違う店」 is another shop.
  - What follows the B has to fit the A. In 「火曜、すみません、水曜は無理です」 and "at 3, actually 2
    people can't come" the B starts a statement of its own.
  - With "too" or 「も」 the B is one more, as in "Monday is fine, actually Tuesday is fine too".
  - "Sorry" or 「やっぱり」 count only between two numbers or two days of the week.
  - A filler between two words of the same kind stays, because 「田中さん、えー、中田さんに」 may be a
    correction. Without the 「えー」 it would read as a list.
  - Whatever stands in quotation marks stays.
  - A word that is a filler only sometimes, such as 「なんか」 or "like", needs a pause on both sides.
- **A new line where the user says so, only when it is switched on.** `typed_text` puts one in place of
  「改行」 or "new line", and two in place of "new paragraph". The words need a comma or a full stop on both
  sides, so 「改行してください」 and "a brand-new line" stay. Whisper writes the homophone 「開業」 for 「改行」, so
  「改行」 goes to it as a term, and 「開業」 counts too, but only as a whole sentence. Whoever answers with this
  one word loses it. It is off by default, because a pasted new line can run a command in a terminal.
- **An empty line at a long pause in a long text, only when it is switched on** (added 2026-12-30). Long
  dictations came out as one block. `dictated_text` starts a paragraph where the user is silent for about
  two seconds after the end of a sentence and the paragraph so far, or the line since a spoken 「改行」, has 60
  letters (120 in English). So a pause for thought inside a sentence and short sentences with pauses between
  them change nothing. No model decides what belongs together. In three synthetic dictations of 35 to 55
  seconds (two Japanese, one English), each transcribed in one piece, with two such pauses each and one more
  inside a sentence, a paragraph began at five of the six and nowhere else. At the sixth, Whisper had stopped
  writing full stops. The words stayed the same. With real voices it is not measured. It is off by default
  for the same reason as above.
- **A small display at the bottom of the screen** shows that mojiroku listens, that it works, and what
  went wrong. It replaces notifications, which many users turn off. It is a native panel, because it must
  not take the keyboard from the app that gets the text, and has to show over a full-screen app.
- **The display draws the voice itself.** The same dots draw it in one of six ways: a landscape, a
  stream, strings, a mirror, waves on a flat field, and growing rings. In the landscape, time runs to
  the left, high tones lie further back, and loud ones are hills. The dots turn green from the
  oldest on while the transcript follows the voice. This is a sign of progress and does not say which
  sound is a text already, because most looks show only the last second or two. After the release the
  dots roll up into one of six shapes, and close into a text cursor when the text is there. Looks and
  shapes take turns without a setting, and all 36 pairs come before one comes again. The hills stay on
  the shape, so every dictation looks different. They are measured against
  the voice and the noise of the room, so a soft voice makes them too. Half a second after the text is
  typed the display is gone. It used to show the shape for at least a second and blink as a cursor, and
  with short texts that felt like waiting. With "Reduce motion" it is always the flat field, whose
  dots stay in their places, and the shape stands still.
- **A pen touches the paper at the start and leaves it at the end.** The sounds are our own
  (`design/sounds/dictation.py`), and Settings can turn them off. The first comes when the microphone
  is open, and 0.2 seconds after the press at the earliest, so a quick ⌘C stays silent. The second
  comes when the microphone closes, also when the recording is thrown away, as after a slow ⌘C.
- **Paste with ⌘V and put the clipboard back** after half a second. The next dictation can start
  meanwhile. If another app came to the front in the meantime, the text stays on the clipboard and the
  display says so. A password from a password manager is not put back, because the manager could no
  longer clear it. The dictated text is written for this Mac only (`CurrentHostOnly`), so Universal
  Clipboard does not offer it to the user's other devices.
- **The key for ⌘V comes from the keyboard layout.** An event names a key by its place on the keyboard,
  and on Dvorak another key types the V. The first version always pressed the V of QWERTY, so there the
  text was lost. Now mojiroku asks the layout which key types "v" while ⌘ is held, at each paste. If no
  key does, it is the one of QWERTY.
- Dictation takes the permit for heavy work when the key goes down and does not wait for it. During a
  recording, a transcription or a summary it says why it cannot start.
- Without the microphone permission macOS records silence and reports no error. So dictation asks for it
  when it is turned on, and says so when it was refused.

## Alternatives

- **Type the text as key events:** it leaves the clipboard alone, but the input method of the app in
  front can take the keys and convert them again.
- **Write through the Accessibility API:** it needs no clipboard, but many apps, such as those built
  on web technology, do not offer their text field for writing.
- **Clean up with the summary model:** it was built and tried, see above. It also needs 6 GB of memory
  and a second download.
- **Show the text while the user speaks:** it would have to change under the cursor of another app.
- **Keep the summary model in memory:** the text would come faster, but the memory would stay in use all
  day for a feature that is needed for a few seconds.

## Consequences

- The app gets a new dependency, `tauri-plugin-global-shortcut`, and direct use of AppKit for the
  clipboard, the display and the single key, and of Core Graphics for ⌘V.
- The rules ran over 160,174 everyday sentences from two public collections, 73,004 Japanese and
  87,170 English. They changed 6,347. Only 4 corrections were cut, and all 4 were right. Such sentences
  hold few corrections, so this shows above all that the rules leave a normal sentence alone.
- With synthetic voices, 23 of 27 spoken 「改行」 came out in a form that gives a new line, and 6 of 6 of the
  English words. Without the term Whisper never wrote 「改行」. All 10 sentences that only mention a new line
  or 「開業」 stayed as they were. No real voice was tried, and the file settings of Whisper were used.
- Corrections between other words stay in the text as they were spoken, such as "the red car, no wait,
  the blue car". Lists of exceptions were tried first. Every new example needed another one, and each
  gap lost a word without anyone seeing it.
- No sentence is reworded, and a filler that the rules do not know stays.
- Dictation uses one language, the one chosen for transcription.
