# ADR-0084: Build mojiroku for Windows, without dictation at first

- Date: 2026-12-27
- Status: Accepted as a trial build. Not tried on a real PC yet, and not released.
- Related: [#194](https://github.com/daichi-hotta/mojiroku/issues/194), [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md)

## Context

The core, the models and the user interface do not depend on macOS. What does: the sound of the computer
(ScreenCaptureKit), the graphics card (Metal), the Keychain, the data folder, and dictation, which reads
keys and types into other apps.

## Decision

- **The sound of the PC comes from WASAPI loopback**, through cpal, which already records the microphone.
  It needs no permission. Loopback delivers nothing while no app plays, so a silent stream plays along, and
  what is still missing is filled with silence by the clock. Otherwise the two sides of a meeting would
  drift apart. The capture moves along when the user changes to another output device.
- **The models run on the graphics card through Vulkan**, which works with NVIDIA, AMD and Intel. The
  library comes with the graphics driver and is loaded at the first call. Without it the app sets
  `GGML_DISABLE_VULKAN`, and everything runs on the CPU. The bundled whisper.cpp did not know that switch
  yet and got it from newer versions of ggml.
- **Everything uses the static C runtime.** The prebuilt sherpa-onnx library exists only that way, and the
  user needs no Visual C++ package.
- **Keys go to the Credential Manager, data to `%LOCALAPPDATA%\com.daichihotta.mojiroku`.** The roaming
  folder would copy recordings between the PCs of a company.
- **The texts are those of the Mac with the words replaced** (`frontend/src/i18n/windows.ts`), so that a new
  text needs no second version.
- **Checks run on request**, for pull requests with the label `windows`, and once a week. The builds are
  long, and most changes do not touch the code of a platform.

## Not on Windows yet

| Part | Reason |
|---|---|
| Dictation (ADR-0065) | Its keys, its permission and its typing are written for macOS |
| The question about a call outside the calendar (ADR-0081) | It reads the list of audio processes of macOS |
| Updates in the app | The update file lists only the Mac, and the installer is not signed |
| Ending the sidecars when the app crashes | On macOS a sidecar notices that its parent is gone. On Windows it runs to its end |

An unsigned installer makes Windows warn the user. How to sign is open and decided before a release.
