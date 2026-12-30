# ADR-0084: Build mojiroku for Windows, without dictation at first

- Date: 2026-12-27
- Status: Accepted. Tried on one PC (NVIDIA RTX 2060). Amended by ADR-0093, which adds dictation.
- Related: [#194](https://github.com/daichi-hotta/mojiroku/issues/194), [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md)

## Context

The core, the models and the user interface do not depend on macOS. What does: the sound of the computer
(ScreenCaptureKit), the graphics card (Metal), the Keychain, the data folder, and dictation, which reads
keys and types into other apps.

## Decision

- **The sound of the PC comes from WASAPI loopback**, through cpal, which already records the microphone.
  It needs no permission. Loopback records one device, and Zoom and Teams can play in a headset while the
  speakers stay the default. So all output devices are recorded and mixed, also those that are connected
  during the recording. The price: a tool that plays the sound of one device on another as well
  (VoiceMeeter, VB-Cable) is recorded twice. The recording screen warns when the default device does not
  open or no device is left. Another device that does not open only goes to the log, because most of
  them play nothing.
- **The app plays nothing while it records a meeting.** Loopback also takes in the sound of mojiroku
  itself, which macOS can leave out. An old recording played during a meeting would end up in the
  transcript as the other side.
- **The clock decides how long the track is.** Loopback delivers nothing while no app plays. What is missing
  is filled with silence, and short losses add up until they are filled. Otherwise the two sides of a
  meeting would drift apart. Time asleep is left out, because the microphone records nothing then either.
- **The models run on the graphics card through Vulkan**, which works with NVIDIA, AMD and Intel. The
  library comes with the graphics driver and is loaded at the first call. Without it everything runs on
  the CPU: the app sets `GGML_DISABLE_VULKAN` for the sidecars, and the bundled whisper.cpp got the same
  switch and looks for the library itself. A card with too little memory for the model of the minutes
  gets a part of it, and at last nothing (`load_model` in `mojiroku-llm`). The smaller speech models go
  to the CPU as a whole when they do not fit.
- **Each model runs once before the user needs it** (`src-tauri/src/first_use.rs`). On the RTX 2060 the
  first transcript and minutes, of a recording of two minutes, took over two minutes and the second
  ones under one. After a restart of the PC, ten minutes of recording took 2 min 10 s, so reading the
  models from the disk is not what takes long. ggml keeps no compiled programs itself, and we take it
  that the graphics driver compiles them at the first run and stores them. The app now does this run
  after the download, and once after each update of the app, with made-up sound and text. A recording,
  a job, minutes or a dictation end it, and it tries again later. A Mac does the same since 2026-12-30, only
  with Whisper ([ADR-0065](ADR-0065_Dictate_into_other_apps_without_a_language_model.md)). Whisper runs inside the app and finishes loading
  first, which a transcript would have to wait for as well. The setup on the first day also fetches the
  model for the speakers, so that it can run ahead. The model of the minutes (up to 5.7 GB) still comes
  with the first minutes, and those pay for its first run too, unless the user fetches it in the
  settings before. A new graphics driver, or a card that was full during this run, can make the first
  real run slow again.
- **Everything uses the static C runtime.** The prebuilt sherpa-onnx library exists only that way, and the
  user needs no Visual C++ package.
- **Keys go to the Credential Manager, data to `%LOCALAPPDATA%\com.daichihotta.mojiroku`.** The roaming
  folder would copy recordings between the PCs of a company.
- **The texts are those of the Mac with the words replaced** (`frontend/src/i18n/windows.ts`), so that a new
  text needs no second version.
- **Checks run on request**, for pull requests with the label `windows`, and once a week. The builds are
  long, and most changes do not touch the code of a platform.

## Alternatives

| Instead of | Considered | Why not |
|---|---|---|
| Recording every output device | Process loopback, which records all apps except mojiroku. No sound twice, and playback could stay | cpal does not have it, Microsoft documents it only from build 20348 on, and it needs code of our own against COM. The first choice if the trial shows problems with several devices |
| Recording every output device | Only the default device | A call in a headset would be lost |
| Vulkan | CUDA | Only NVIDIA, and hundreds of MB more to install |
| Vulkan | Only the CPU | Smaller and simpler, but we expect the minutes to take too long. Not measured |
| Running each model once | A pipeline cache of our own in ggml | Three copies of ggml to change (whisper.cpp, llama.cpp, transcribe.cpp), and the first run would stay slow |
| The static C runtime | The dynamic one | We would have to build sherpa-onnx ourselves |

## Not on Windows yet

| Part | Reason |
|---|---|
| The question about a call outside the calendar (ADR-0081) | It reads the list of audio processes of macOS |
| Updates in the app | The Microsoft Store does this. The app does not ask mojiroku.com for a new version |
| Ending the sidecars when the app crashes | On macOS a sidecar notices that its parent is gone. On Windows it runs to its end |

An unsigned installer makes Windows warn the user. The release therefore goes through the Microsoft Store, which
signs the app and updates it ([ADR-0087](ADR-0087_Offer_mojiroku_for_Windows_in_the_Microsoft_Store.md)).
