# 0022. Sign releases with Apple Developer ID and notarize them

- Status: Accepted
- Date: 2026-07-03

This supersedes unsigned distribution in [ADR-0011](./ADR-0011_配布は未署名dmgでCloudflareとReleases.md). Hosting stays the same.
See [ADR-0017](./ADR-0017_会議モードのシステム音声キャプチャ.md) for the permission issue and [ADR-0020](./ADR-0020_自動リリースパイプライン.md) for release CI.

## Context

Apple approved our Developer Program membership in July 2026 ($99/year). macOS 26
removed right-click Open. Users of unsigned downloads often had to clear the
“damaged” warning with `xattr -dr com.apple.quarantine`. Updates changed the ad hoc
cdhash and invalidated microphone and screen capture permissions, requiring removal
and re-addition in Settings. Notarization addresses quarantine. Developer ID gives
TCC a stable designated requirement across updates.

On 2026-07-03 we checked Tauri v2 documentation and tauri-bundler source.

- `APPLE_CERTIFICATE` (base64 .p12) and `APPLE_CERTIFICATE_PASSWORD` let Tauri create
  and delete a temporary keychain. No manual `security` step is needed. Setting
  `APPLE_SIGNING_IDENTITY` makes a mismatch fail. Missing environment variables only
  trigger a warning and skip signing.
- `APPLE_API_ISSUER`, `APPLE_API_KEY` and `APPLE_API_KEY_PATH` enable automatic
  notarization and stapling of the app without a Team ID. Failure stops the build,
  but missing values only warn. The DMG gets signed only.
- Tauri creates the updater archive after stapling the app and signs the
  `mojiroku-llm` external binary with the same identity and hardened runtime.
- Hardened runtime requires the audio-input entitlement even to request microphone
  permission. ScreenCaptureKit uses TCC alone. ggml/Metal generates no CPU code,
  WKWebView JIT runs in an Apple-signed process and `/usr/lib/swift` libraries are
  Apple-signed. No exceptions for library validation, JIT or unsigned executable
  memory are needed.

## Decision

Use Developer ID Application signing, hardened runtime and notarization in
`release.yml`. Distribute the signed DMG and `.app.tar.gz`.

1. Drive signing through CI environment variables. Set only `hardenedRuntime: true`
   and `entitlements: "entitlements.plist"` in `tauri.conf.json`. Omit `signingIdentity`
   so local `just build` remains unsigned.
2. Grant only `com.apple.security.device.audio-input` in `src-tauri/entitlements.plist`.
3. Use an App Store Connect API key to avoid 2FA and session expiry. Let Tauri
   notarize and staple the app. Run `notarytool submit` and `stapler staple` on the DMG.
4. Stop before building if any required secret is missing. Before publishing, verify
   minisign and check the app, extracted updater app and DMG with `codesign --verify`,
   `stapler validate` and `spctl`. Keep ADR-0020's updater keys and manifest independent.
5. Allow Apple Development signing in `scripts/dev-sign-run.sh` via the ignored
   `.mojiroku-dev-sign.env` or environment. Fall back to self-signed `mojiroku-dev`.
   Development omits hardened runtime and entitlements.

## Consequences

Users can double-click a quarantined download. Keep xattr instructions on the site
and in install-macos.md only for older versions. Moving from ad hoc 0.3.x to
Developer ID 0.4.0 requires one new microphone and screen grant. Signed updates
retain permissions.

Allow 5–15 extra CI minutes and a 150-minute timeout for slow notarization.
Manage the five-year Developer ID certificate, .p12 and password, App Store Connect
.p8 and six GitHub secrets. Development certificates expire annually. Recreate
them and grant TCC once more.

### Hardware verification on macOS 26.5, 2026-07-03

- A CI dry run passed dual-track ScreenCaptureKit transcription, Swift library
  resolution, microphone capture and Metal summaries under hardened runtime.
- Gatekeeper accepted the quarantined DMG as “Notarized Developer ID” with no
  launch warning. Restart after granting screen recording or live text may look empty.
- Sequoia's private window picker bypass prompt returned on first launch after a
  cdhash change. It stayed absent on a third launch of the same binary. Consider
  `SCContentSharingPicker` if frequency becomes a problem.
- The signed 0.3.0 to 0.4.0 update downloaded, verified minisign, replaced and
  restarted the app with Developer ID and staple still valid.
- Copying a quarantined app into `/Applications` via CLI tools such as ditto can
  trigger App Translocation and block replacement from the random read-only path.
  Finder drag and updater installation avoid this. For CLI testing clear quarantine
  with `xattr -dr com.apple.quarantine`.

## Update on 2026-12-18 (Issue #176)

Move keys to GitHub environment `signing` restricted to `develop` and `main` so PR
workflows cannot read them. Map `MOJIROKU_APPLE_CERTIFICATE`,
`MOJIROKU_APPLE_CERTIFICATE_PASSWORD`, `MOJIROKU_APPLE_SIGNING_IDENTITY`,
`MOJIROKU_APPLE_API_ISSUER`, `MOJIROKU_APPLE_API_KEY` and
`MOJIROKU_APPLE_API_KEY_CONTENT` to Tauri's `APPLE_*` names. Old repository
`APPLE_*` secrets can be removed after v0.8.0.

On each push to `develop`, `.github/workflows/signed.yml` produces a release-equivalent
signed and notarized DMG and checks installation and launch. Build without keys.
The signing job never runs build code. Splitting `release.yml` remains future work.

When Apple changes its agreement, notarization returns HTTP 403 “required agreement
missing or expired” until acceptance. Propagation took about 40 minutes.
