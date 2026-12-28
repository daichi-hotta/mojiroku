# ADR-0081: Ask about a call when Zoom or Teams opens the microphone

- Date: 2026-12-27
- Status: Accepted. Not yet tried with a real Zoom or Teams call on a Mac.
- Related: [#3](https://github.com/daichi-hotta/mojiroku/issues/3), increment 2 of [ADR-0026](ADR-0026_会議開始の自動録音プロンプト.md)

## Context

The calendar prompt (ADR-0026) helps only with meetings that are in the calendar. For a call that starts
without one, the user has to think of mojiroku. ADR-0026 planned to look at the running processes, and
ruled out listening: an open microphone needs a permission, shows the orange dot, and breaks the promise
that mojiroku records only on a click.

A running process says little. Zoom and Teams stay open all day, and the name of the process that Zoom
starts for a meeting is not documented.

## Decision

- **mojiroku reads which apps have the microphone open.** Since macOS 14.2, CoreAudio lists the processes
  that use audio, with a bundle ID and whether each one has an input running. Reading the list opens no
  microphone and needs no permission.
- **Only Zoom and Teams count**: `us.zoom.xos`, `com.microsoft.teams2` and `com.microsoft.teams`, each with
  the parts below it. In a Teams call the microphone belongs to `com.microsoft.teams2.modulehost`. All other
  apps in the list are ignored, and nothing about any app is saved or logged.
- **One question for each call.** mojiroku looks every ten seconds. The question comes when two looks in a row
  found the microphone open, because the audio settings of an app also open it for a moment. The call is over
  when the microphone was closed for 30 seconds. An open question then goes away, and the next opening is a new
  call. Zoom and Teams are followed separately, but there is one card: the question about the later call
  replaces the open one, which does not come back.
- **The calendar comes first.** There is no question while mojiroku records, or from ten minutes before a
  meeting in the calendar until its end. An open question goes away then. This also holds for an event the user silenced. If the calendar
  prompt is off, mojiroku does not read the calendar, and only this question is asked. Right after the start
  of mojiroku, the question waits up to a minute for the calendar.
- **The question is the prompt of ADR-0026**: a notification and a card in the app. Only a click records. The
  card names the app and has no choice of kind, because a call is online. The recording starts without a
  title, so it gets one from the summary (ADR-0047). An event of that time that is no meeting, such as a lunch,
  does not name it.
- **It has its own switch, off by default**: `call_record_prompt`. While it is off, the list is not read.

## Not noticed

| Case | Reason |
|---|---|
| Google Meet, and Zoom or Teams in a browser | The microphone belongs to the browser, which also opens it for other pages |
| Slack huddles, FaceTime, Webex and other apps | Not in the list of apps. Each one needs a check of its bundle ID first |
| macOS before 14.2 | The list of processes does not exist |
| A second call in the same app within 30 seconds of the first | It looks like a microphone that was closed for a moment |
| A Zoom or Teams call that is joined without opening the microphone | Nothing in the list tells it from an idle app |

The setting says that it works for the Zoom and Teams apps only and not in a browser.

## Alternatives

- **Look for the process of a Zoom meeting:** needs no macOS 14.2, but rests on an undocumented name that can
  change with any update. No such name is known for Teams.
- **A message from CoreAudio at each change instead of a look every ten seconds:** needs a listener for every
  process that comes and goes. A look is short, and the question waits ten seconds anyway.
- **Count any app that opens the microphone:** dictation, voice messages and games would ask too.
- **Read the titles of windows to find Google Meet:** needs the permission for screen recording.
- **Stop the recording when the call ends:** out of scope of #3.

## Consequences

- A look every ten seconds is the cost while the switch is on. The test `looking_is_cheap` prints how long
  one takes and fails above 100 ms. On the Mac of the CI it was 4 ms, with 12 processes in the list.
- Someone who joins muted may get no question, or one only after they unmute. Whether Zoom and Teams keep the
  microphone open while muted is to be seen with real calls. An app that lets go of it would also bring the
  question again after a mute of 30 seconds.
