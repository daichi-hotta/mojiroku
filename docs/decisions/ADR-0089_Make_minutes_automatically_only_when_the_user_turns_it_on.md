# ADR-0089: Make minutes automatically only when the user turns it on

- Date: 2026-12-28
- Status: Accepted
- Related: [ADR-0047](ADR-0047_Auto-title_recordings_locally_after_transcription.md),
  [#603](https://github.com/daichi-hotta/mojiroku/issues/603)

## Context

Minutes were made only on a click, so many meetings never got any. Making them takes minutes, holds the permit
for heavy work (`HEAVY_ML_JOB`) and, with an API key, sends the transcript to an outside service.

## Decision

- **A setting, off by default** (`auto_minutes`). An update never starts to make minutes by itself.
- **Only with the AI on this Mac, and only when its model is on the disk.** Nothing is sent or downloaded
  without a click, as for automatic titles (ADR-0047). The backend checks this again when it starts, because
  the settings can change after the check of the window.
- **Once per transcript, and only when the recording has no minutes.** Minutes that exist are never replaced.
  What the user stopped, and what failed, is not tried again. The button stays.
- **A recording goes first.** Automatic minutes wait while one runs. When one starts, they are stopped and made
  again after it, because live captions need the permit. Minutes started with the button are never stopped.
- **So does what the user does meanwhile.** A dictation or a summary that the user starts stops them too, and
  they are made again after it (`summarize.gave_way`). Jobs in the queue wait for them as for other heavy work.
- **A line or a name that is being typed goes first too.** Making minutes closes the field and would lose the text.
- **The app window drives it** (`frontend/src/lib/autoMinutes.ts`) with the command of the button. The window
  lives on when it is closed, and running, stopping and showing a summary already work there.

## Alternatives

- A new kind of job in the queue: it would survive a restart, but needs the progress, the stop and the display
  of a summary a second time.
- On by default: it would use the battery and the memory of a Mac after every recording without a question.

## Consequences

- Recordings that still wait when the app quits get no automatic minutes.
- Minutes that were stopped start from the beginning, so they take longer on a busy Mac.
