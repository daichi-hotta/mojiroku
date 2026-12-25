# Install mojiroku on macOS

You need an Apple Silicon Mac (M1 or later) with macOS 11 or later.
Since v0.4.0, releases have an Apple Developer ID signature and Apple notarization (ADR-0022).
The [website](https://mojiroku.com/en/) also covers these steps.

1. [Download the disk image](https://mojiroku.com/download). Open it and drag
   `mojiroku.app` to Applications.
2. Double-click mojiroku in Applications.
3. Allow several GB of disk space for the models. The app downloads them automatically
   for transcription, summaries and voice activity detection.
4. Allow microphone access when you start recording. In meeting mode, allow screen
   recording so mojiroku can capture system audio.

Local processing keeps audio and text on your Mac. Optional cloud services can send
data to the provider you choose.

When you upgrade from v0.13.0 or earlier, macOS treats mojiroku as a new app, because its bundle
identifier changed (ADR-0079). Your meetings, settings and models move by themselves. macOS asks
once more for the microphone, screen recording and notifications, for dictation, and for saved keys
of connected services.

When you upgrade from v0.3.0 using the in-app updater, macOS asks for microphone and
screen recording permissions once more because the signing identity changed.

To uninstall, move `mojiroku.app` to the Trash. Your data stays in
`~/Library/Application Support/com.daichihotta.mojiroku/`. Up to v0.13.0 the folder was
`com.daichi0812.mojiroku`, which is now a link to the new one.

## Older unsigned releases (v0.3.x and earlier)

macOS can report that an unsigned download “is damaged and can't be opened.”
Use a current signed release if possible. Only for a verified, trusted copy of an old
unsigned build, you can remove the quarantine attribute in Terminal.

```bash
xattr -dr com.apple.quarantine /Applications/mojiroku.app
```

We verified this on macOS 26 (Tahoe), which removed the right-click Open shortcut
for bypassing this warning. If macOS says it cannot verify the developer, look for
**Open Anyway** under **System Settings → Privacy & Security**.
