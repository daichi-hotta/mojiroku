# ADR-0056: Keep what runs on the user's computer public, and mojiroku's servers and operations private

- Date: 2026-12-21
- Status: Accepted (@daichi-hotta chose this boundary on 2026-12-21)
- Related: [ADR-0027](ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) (AGPL-3.0 and the CLA),
  [ADR-0053](ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md) (the claude.ai relay),
  [ADR-0054](ADR-0054_Optional_mojiroku_accounts_with_Apple_and_Google_sign-in.md) (optional accounts), #254 (paid tier)

## Context

mojiroku is public under AGPL-3.0, with a CLA so the license can change later (ADR-0027). Accounts
(ADR-0054), the relay (ADR-0053) and a paid tier (#254) add code that runs on mojiroku's own servers,
not on the user's computer. An audit of this repository on 2026-12-21 found no secret values, but it
did find operational names that did not need to be public: where secrets are kept, the developer's own
deployment, runners and private repositories. There was no rule for where such things belong.

Well-known projects draw the line in different places:

| Project | Public | Not public |
|---|---|---|
| Firefox | All of the code (MPL 2.0) | The name and logo (trademarks) |
| VS Code | The editor (Code - OSS, MIT) | Branding, telemetry endpoints, the Marketplace connection, some extensions |
| Bitwarden | Clients and most of the server (GPL / AGPL) | Enterprise features, readable in the same repository under `bitwarden_license/` but paid for production use |
| Claude Code | Issues and documentation | The code |

## Decision

**What runs on the user's computer is public. What mojiroku runs on its own servers, and how it is
operated, is private, except the parts that carry meeting content.**

| Goes in | What |
|---|---|
| Public `daichi-hotta/mojiroku` (AGPL-3.0) | The app, the core crates, `mojiroku-mcp`, the landing site, the claude.ai gateway and relay (`workers/mcp-gateway`), ADRs and docs for product decisions |
| A private repository | Server code that does not carry meeting content: the account service (ADR-0054), billing and the paid tier; deployment settings with real hostnames and IDs; runbooks, where secrets are kept, security reports, private evaluation references |

- **The relay stays public** because meeting text passes through it. Anyone can check that it does
  not store or log bodies, as ADR-0053 promises. Any later server code that handles meeting content
  (for example sync) follows the same rule, unless a later ADR decides otherwise.
- **The public repository names settings, not places.** A guide says which environment variable or
  secret to set; where its value is kept goes in the private repository. The private repository's
  own name stays out of this one too. AGENTS.md has the rule, and
  `scripts/ci/check-pitfalls.sh` enforces part of it.
- **Product decisions stay public as ADRs,** including decisions about private services. Their
  operational details do not.
- **The name and logo** get usage rules later, in their own ADR, as Firefox does.

## Alternatives

| Option | Why not |
|---|---|
| Everything public, as now | Operational names and the developer's own setup end up in a public repository |
| One public repository with a separate license folder (Bitwarden) | Paid code would still be readable by anyone, and there is still no place for operations |
| Close more of the app | Gives up what ADR-0027 chose AGPL for, and the "check it yourself" trust that a local-first app depends on |

## Consequences

- `workers/account` from ADR-0054 is built in the private repository, not here. Nothing is built yet.
- Code already published here stays available under AGPL-3.0. Only code written from now on can go
  to the private repository. @daichi-hotta holds the copyright, and the CLA covers outside
  contributions, so moving code that was written here later is possible, but its published versions
  stay AGPL.
- The private repository has no outside contributors and no fork PRs, so it may use a self-hosted
  runner. This repository still must not (AGENTS.md "GitHub Actions").
- Services in the private repository are covered by the privacy policy, not by public code. The
  policy must describe what they store before they ship.
