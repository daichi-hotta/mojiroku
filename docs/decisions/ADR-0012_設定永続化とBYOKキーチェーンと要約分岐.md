# 0012. Persist settings, store BYOK secrets in Keychain and route summary requests

- Status: Accepted
- Date: 2026-06-27

## Context

Phase 6 needs persistent preferences and secure tokens for Notion, Slack and cloud
summaries. `SettingsView` previously kept only React state. The spec (§8) proposed
`keyring` for user keys. We verified that `dialog:default` includes `allow-save` and
Rust `std::fs` needs no JavaScript filesystem plugin or capability. `keyring` v3
supports the login keychain through `apple-native` and security-framework without a
plugin. Core's `byok.rs` already implements `SummarizeProvider::summarize(transcript, template)`.

## Decision

- Persist `Settings { engine, provider, model, save_recordings, send_usage }` in
  `app_data_dir/settings.json` beside the database and models. Use `serde_json`,
  per-field `serde(default)` for old files and an atomic temporary write and rename.
- Keep each secret in Keychain under `byok_api_key_<provider>` to avoid sending keys
  to the wrong service. Only Rust reads keys. Expose `set`, `delete` and `has` via
  `#[tauri::command(async)]` so permission dialogs leave the event loop responsive.
  Return errors on failure. Never fall back to plain text.
- The `summarize` command reads `settings.engine`. For `cloud`, look up the key and
  run the blocking BYOK provider inside `spawn_blocking`. Keep the existing local
  sidecar path ([ADR-0007](./ADR-0007_要約llamaを別バイナリsidecarに分離.md)) as the default.
- Allow model edits. Resolve a blank model to the provider default before calling the
  API. Anthropic's `claude-3-5-sonnet` series retired on 2025-10-28 and returns 404.
  Default to `claude-sonnet-4-6`.
- Disclose transcript transfer to the provider in the settings privacy banner, BYOK
  controls and `TemplateModal`. The modal reads the actual engine and promises no
  transfer only for local generation.

## Consequences and risks

Unsigned or ad hoc signed apps may prompt for Keychain access. macOS can prompt after
each dev rebuild because binary identity changes. On 2026-06-27 unsigned `just dev`
successfully persisted settings, saved and read a key and generated an Anthropic
summary with `claude-sonnet-4-6`. Availability depends on the account. Retest the
distributed DMG with its stable ad hoc signature.

Surface the provider's HTTP error message and reject empty content even on HTTP 200.
The UI discloses that `save_recordings` and `send_usage` only persist values for now.
Recording retention and telemetry behavior come later, as do Notion and Slack.
Free-form model edits save on every keystroke without debouncing.
