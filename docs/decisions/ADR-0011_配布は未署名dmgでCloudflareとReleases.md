# 0011. Distribute an unsigned DMG through a Cloudflare site and public GitHub Releases

- Status: Accepted. [ADR-0022](./ADR-0022_AppleDeveloperID署名とnotarization.md) superseded unsigned distribution on 2026-07-03. The Cloudflare site, public releases, stable name and 302 remained.
- Date: 2026-06-27

## Context

Phase 4 needs a free site at `mojiroku.com` so beta testers can download the app
and report how it works. We verified three constraints.

- macOS 26 Tahoe removed Gatekeeper's right-click Open override. Quarantined unsigned
  downloads may require System Settings → Privacy & Security → Open Anyway or
  `xattr -dr com.apple.quarantine`. A smooth first launch effectively requires Developer
  ID signing and notarization ($99/year for Apple Developer membership).
- At the time the app repository was private. Publishing GitHub Pages required Pro or
  Team, and private release assets required authentication.
- Cloudflare's free plan supported commercial use, unlimited bandwidth, custom domains
  and integration with private repositories.

## Decision

Initially ship an **unsigned DMG**, host an Astro site on Cloudflare and publish binaries
through GitHub Releases in the public `mojiroku-releases` repository.

### Signing and hosting

Leave signing and notarization out of tauri.conf. Document first launch on the site and
in `docs/guides/install-macos.md`. Test a quarantined DMG on a clean macOS 26 Mac.
Reconsider paid signing in Phase 5 if installation is too difficult.

Use static Astro output without JavaScript. GitHub Pages had private repository and
commercial terms constraints. Follow Cloudflare's new default of Workers static assets
with `assets.directory: ./dist` in `landing/wrangler.jsonc`. No Worker script or `main`
is needed. Keep `landing/` in the app repository. Cloudflare Git integration builds
on pushes to `main` with `cd landing && npm install && npm run build`, then deploys
with `npx wrangler deploy`.

### Releases

Keep source private and publish only the DMG, proprietary EULA and release notes.
Originally we avoided MIT or Apache to limit grants for a closed commercial product.

> [ADR-0027](./ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) superseded that licensing decision on 2026-08-21. We published the source
> to earn trust. AGPL-3.0-or-later applies from v0.6.0. The previous EULA
> (`LICENSE-legacy-eula.txt`) still covers v0.5.1 and earlier.

The DMG is about 12 MB because models download at startup. At beta scale free R2
egress has little benefit. Consider pointing `dl.mojiroku.com` to R2 as demand grows.

### Stable links

Send visitors to `mojiroku.com/download`. Cloudflare `_redirects` supports external
302 redirects for both Workers and Pages static assets. A single destination change
can later move downloads to R2 without breaking bookmarks or future updater links.

`releases/latest/download/...` resolves only for published releases outside drafts
and prereleases. Publish a full release first or target a fixed tag for a beta.
Keep the version-independent asset name `mojiroku-macos-aarch64.dmg`. Publish the
release before the site and domain so the redirect ends in HTTP 200.

## Consequences

Technical beta testers can follow one-time unsigned launch instructions. Build locally
with `just build` until Metal and whisper.cpp CI builds stabilize. Defer signing,
notarization, automatic updates, R2 and Windows to Phase 5 or later.
Follow every redirect with `curl -IL` to catch a GitHub 404 behind a successful 302.

## Verification

On 2026-06-27 the Astro build included `dist/_redirects`. We inspected desktop and
mobile layouts and launched the 12 MB unsigned DMG after removing quarantine.
Public v0.1.0 used the stable name and `curl -IL .../releases/latest/download/mojiroku-macos-aarch64.dmg`
ended in HTTP 200. We moved from `mojiroku.daichi8120.workers.dev` to `mojiroku.com`
by delegating nameservers from Onamae.com to Cloudflare and enabling Universal SSL.
`curl -IL https://mojiroku.com/download` also reached the DMG with HTTP 200.

On clean macOS 26 the quarantined download showed a “damaged” warning.
`xattr -dr com.apple.quarantine /Applications/mojiroku.app` allowed it to open.
That became the primary beta procedure since right-click Open was gone. Open Anyway
applied to a different warning. Plan paid signing for wider distribution.
