# 0027. Open the source under AGPL-3.0-or-later with a contributor agreement

- Status: Accepted, supersedes the proprietary licensing decision in [ADR-0011](./ADR-0011_配布は未署名dmgでCloudflareとReleases.md)
- Date: 2026-08-21

See [ADR-0011](./ADR-0011_配布は未署名dmgでCloudflareとReleases.md) for the original EULA, [ADR-0020](./ADR-0020_自動リリースパイプライン.md) for runner costs and [ADR-0022](./ADR-0022_AppleDeveloperID署名とnotarization.md) for signed releases.

## Context

Users should be able to check our claim that local processing sends no data away.
Obsidian earns trust in part because users can inspect their own plain Markdown
files. Files alone cannot show whether an app communicates externally. Publishing
the source gives users a practical way to inspect that behavior.

ADR-0011 assumed a closed commercial product and chose a custom EULA to avoid
unintended grants under MIT or Apache. The EULA in `mojiroku-releases` prohibited
redistribution, modification and reverse engineering for v0.1.0 through v0.5.1.
Moving to copyleft expands rights for new releases.

## Decision

Use **`AGPL-3.0-or-later`** and require a contributor license agreement (CLA) that
grants rights while contributors retain copyright.

### 1. Why copyleft

Most privacy-focused, local-first desktop apps we compared used copyleft or closed
source. Copyleft also signals a commitment to protecting user data, which matters
when the goal is trust.

| Product | License | CLA | Revenue |
|---|---|---|---|
| Joplin | AGPL-3.0, switched from MIT in December 2022 | License grant | Sync |
| Logseq | AGPL-3.0 | Yes | Sync |
| Standard Notes | AGPL-3.0 | Insufficient for relicensing, see below | Sync |
| Signal | GPL-3.0 | License grant | Donations |
| Cryptomator | GPL-3.0 and commercial | License grant | In-app purchases |
| Bitwarden | AGPL/GPL and `bitwarden_license/` | Prefers assignment | Sync |
| KeePassXC | GPL-2/3 | None | Donations only |
| Obsidian | Closed | — | Sync and Publish |

### 2. Limits of protection

Comparable transcription projects used MIT, including Meetily (29.7k stars), Buzz
(21.1k), Vibe (7.2k), anarlog (9.1k) and whisper.cpp (53.1k). We depart from that
pattern for the trust reasons above.

Copyleft limits closed copies. Competitors can still fork, improve and sell a
compliant open version. A license cannot prevent every false authorship claim.
The permissive licenses of whisper.cpp, sherpa-onnx and llama.cpp let others build
similar products independently. Trademarks protect names. Continued development
sustains the product's position.

### 3. Source-available alternatives

We considered BUSL 1.1, FSL, Elastic License 2.0, SSPL and n8n's Sustainable Use
License. Their restrictions on hosting or managed services address situations like
AWS and Elastic and have limited relevance to this desktop distribution.
PolyForm Shield and Perimeter directly restrict competing uses, including desktop
apps. They lack OSI approval, so we could not describe the project as open source.
That would undermine the purpose of disclosure.

### 4. Contributor rights

AGPL/GPL contributions alone do not give the project permission to relicense
others' work. Without additional rights we would need consent from all contributors.
Standard Notes withdrew a proposed move away from AGPL after contributor objections
in 2023. It lacked a suitable CLA. MIT and Apache-2.0 expressly allow sublicensing.
For example, screenpipe moved from MIT to a custom commercial license on 2026-06-09.

Use a broad grant including relicensing rights. Contributors retain copyright as in
Joplin, Signal and Cryptomator (“reserve all right, title, and interest”). We need
no Bitwarden-style preference for assignment.

A CLA adds friction and may signal future proprietary plans to some contributors.
GitLab dropped its CLA for a DCO in 2017. A DCO would leave us without the rights
needed to change licenses or pursue Mac App Store distribution.

### 5. Mac App Store

GPL/AGPL conditions are generally considered incompatible with App Store terms.
Rights holders with sufficient rights to the whole work can offer it under another
license. Cryptomator uses its commercial license for App Store distribution while
also offering GPL-3.0.

Our review found no GPL-only license among 634 dependencies. We used 15 MPL-2.0
dependencies unmodified and planned attribution. `r-efi` 5.3.0 and 6.0.0 offer
`MIT OR Apache-2.0 OR LGPL-2.1-or-later`, so MIT was available. Incompatible
third-party terms would have blocked this route.

### 6. Earlier releases

Apply AGPL from v0.6.0. Keep v0.5.1 and earlier under the previous EULA. Replace
`LICENSE` in `mojiroku-releases` with AGPL, preserve `LICENSE-legacy-eula.txt`
and leave historical assets intact.

### 7. Start a new public repository

Remove `agents/`, which held Notion operating rules and three private page URLs.
Create the public repository from a single anonymized HEAD commit. Rename and
retain the old repository privately for historical reference.

The history also contained four third-party names in eleven places in ADR-0018,
linked to voice cosine scores without consent. A macOS crash report persisted in
`docs/error.md` (added accidentally in `06f2d02`, removed in `6a0a39e`).
On 2026-08-21 `git ls-remote origin 'refs/pull/*/head'` showed 29 PR references.
All reached the sensitive history. GitHub manages those references. Clients cannot
delete them and old SHA links could remain accessible after `git filter-repo`.

The public repository loses 318 commits (`git rev-list --count --all`), 29 PR
discussions and the edit history of 27 ADRs. It retains the final ADRs and docs
with their decisions, while omitting the path of individual changes.

> **Update, 2026-12-21**. The author deleted the private archive after checking
> that the latest `feat/oss-agpl-license` tree matched this repository's first
> commit and that its ancestor `develop` already contained the work from unmerged
> branches. Only the history listed above was lost. Deletion also removed the
> names, voice scores and crash report from GitHub.

## Verification

- On 2026-08-21 `cargo metadata --format-version 1 --no-deps` reported
  `AGPL-3.0-or-later` for all four crates. Each needs explicit
  `license.workspace = true` to inherit the workspace license.
- From v0.6.0, `bundle.resources` in `src-tauri/tauri.conf.json` includes `LICENSE`
  and `NOTICE` inside the app. Through v0.5.1 neither was bundled.
- On 2026-08-21 gitleaks 8.30.1 with `gitleaks detect --log-opts="--all"` found
  three false positives. The Cloudflare Web Analytics beacon in
  `landing/src/layouts/Layout.astro` is a public HTML identifier. Two Crash Reporter
  Keys in the historical report were device UUIDs rather than credentials.
  Apple had anonymized the user paths.

## Consequences

- Some organizations restrict AGPL. Google bans it internally. Our target Japanese
  organizations may have different policies. The effect on disclosure obligations
  for purely internal use remains uncertain.
- For desktop distribution AGPL and GPL-3.0 work similarly. AGPL's network provisions
  could matter for a future end-to-end encrypted sync server.
- Configure `cla-assistant` after publication and before accepting any PR. Its
  GitHub App could not see the private repository.
- Public GitHub Actions macOS runners are free, replacing ADR-0020's private 10× rate.
- Avoid `bundle.licenseFile`. Tauri passes it to `create-dmg --eula`, blocking
  access to the mounted DMG until users accept the full AGPL text. Preserve the
  simple opening experience achieved by signing and notarization.
- Map `bundle.resources` as `{"../LICENSE": "LICENSE", "../NOTICE": "NOTICE"}`.
  As verified in tauri-utils 2.9.3, array syntax makes `resource_relpath` translate
  `..` to `_up_` and would yield `_up_/LICENSE`. Mapping keeps exact destinations.
  Alongside public source, include notices because whisper.cpp's MIT terms apply
  to binary distribution too.
