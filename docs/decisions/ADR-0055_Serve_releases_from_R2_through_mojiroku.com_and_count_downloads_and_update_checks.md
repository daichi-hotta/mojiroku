# ADR-0055: Serve releases from R2 through mojiroku.com, and count downloads and update checks

- Date: 2026-12-21
- Status: Accepted (@daichi-hotta asked to go ahead with #211 and #202 on 2026-12-21)
- Related: Issue #211 (parent), #212 (R2 and Worker routes), #213 (release upload), #202 (counts),
  [ADR-0011](ADR-0011_配布は未署名dmgでCloudflareとReleases.md) (one public `/download` URL, R2 as the second step),
  [ADR-0020](ADR-0020_自動リリースパイプライン.md) (release pipeline, `/updater/latest.json` proxy),
  [ADR-0075](ADR-0075_Count_which_link_brought_a_visitor_from_a_name_in_the_link.md) (adds the event
  `visit` and the name of the link)

## Context

`mojiroku.com` only fronted GitHub. `/download` was a static 302 in `landing/public/_redirects`, and
`/updater/latest.json` was a Worker proxy of the latest release's `latest.json`. The only numbers we
had were GitHub's cumulative `download_count` per asset: no daily history, bots and repeat downloads
mixed in, and nothing about who still uses the app.

## Decision

### Files on R2, served by the landing Worker

| Path | Answer |
| --- | --- |
| `/releases/v{VERSION}/mojiroku-macos-aarch64.dmg` and `.app.tar.gz` | The R2 object, with its size, ETag and a 1-year immutable cache. `HEAD` works. Any other name is 404, and nothing is listed. |
| `/updater/latest.json` | `latest.json` from R2 (5-minute cache). If R2 has none, the GitHub proxy as before. 503 when neither answers. |
| `/download` | 302 to `/releases/v{VERSION}/…dmg`, the version taken from R2's `latest.json`, when that file is in R2. Otherwise 302 to GitHub's latest `.dmg` as before. |

The bucket is `mojiroku-releases`, private (no `r2.dev` URL), bound as `RELEASES`. Versioned objects
are never overwritten. `latest.json` at the bucket root is written last by each release (#213), so a
failed release leaves users on the previous version.

**Why the GitHub fallback** (#212 asked for a plain 503): the Worker can be deployed before anything
is in the bucket, and R2 takes over from the first release that CI uploads. It also means a hand-copied
`latest.json` can never pin users to an old version while releases still go only to GitHub. Once R2 has
`latest.json`, GitHub is no longer read.

**Why R2 and not Workers static assets:** both files are about 15 MB, under the 25 MiB asset limit, but
static assets would tie every release to a landing deploy and put binaries in the site build. R2 keeps
releases separate. R2 Standard is free up to 10 GB-month, 10M reads a month, and has free egress.

Range requests are not supported. A 15 MB file is cheap to fetch again, and Tauri's updater does not
use Range.

### Counts in Workers Analytics Engine

Each request writes one data point to the dataset `mojiroku_usage` (binding `USAGE`):

| Event | When | blob2 version | blob3 target | blob4 arch | blob5 bot |
| --- | --- | --- | --- | --- | --- |
| `update_check` | `/updater/latest.json` (once per app launch) | `?v=` | `?target=` | `?arch=` | always `0` |
| `download` | `/download` | `unknown` | `unknown` | `unknown` | `0`/`1` |
| `dmg_file` | `GET` of a versioned `.dmg` | from the path | `unknown` | `unknown` | `0`/`1` |
| `update_file` | `GET` of a versioned `.app.tar.gz` | from the path | `unknown` | `unknown` | `0` |

`blob1` and `index1` hold the event name. The app sends its version, target and arch by the Tauri
updater variables in `tauri.conf.json`
(`latest.json?v={{current_version}}&target={{target}}&arch={{arch}}`). Builds before this change send
no query and count as `unknown`. A query value that is not 1-32 characters of `[0-9A-Za-z._-]` is
stored as `other`, so the field cannot carry an identifier.

**Stored:** the event, version, OS target, arch, a 0/1 bot flag from a User-Agent pattern, and the
time Analytics Engine adds. **Not stored:** the IP address, the User-Agent itself, any cookie or ID.
A failed write never changes the response.

**CI is not counted (added 2026-12-22).** The macOS jobs start the built app many times a day, with the
version of the current release, so their update checks could not be told apart from real launches.
Test launches now set `MOJIROKU_NO_UPDATE_CHECK=1`, which leaves the updater plugin out, so the app sends
no request. The Worker answers the workflows' own checks (`?v=deploy-check`, `?v=release-check`) without
writing a data point. Neither needs a new stored field.

`scripts/usage-stats.sh` reads the last 30 days through the Analytics Engine SQL API. Data is kept for
3 months.

## Consequences

- The privacy policy (JA and EN) now says that update checks and downloads are counted, what is
  recorded, and that no IP address or identifier is stored.
- These are counts, not people. One person who opens the app twice counts twice; an app left open for
  days counts once. Unique users would need a per-install ID or accounts (ADR-0054), a separate decision.
- GitHub `download_count` stops growing for downloads through `mojiroku.com` once R2 serves them.
- The landing deploy token needs R2 permission for the binding, and `wrangler deploy` fails if the
  bucket is missing. The bucket was created on 2026-12-21.
- GitHub Releases stay as release notes and the fallback.

### Release upload (#213)

`release.yml` uploads after notarization and before the GitHub draft: the two versioned files first
(`If-None-Match: *`, size checked; a re-run passes only if the object's ETag equals the local MD5),
then `latest.json`. The updater `url` becomes the versioned
`https://mojiroku.com/releases/v{VERSION}/mojiroku-macos-aarch64.app.tar.gz`, so an update never
fetches a file that does not match its signature. The credentials are an R2 API token for this bucket
only (Object Read & Write), stored as `MOJIROKU_R2_ACCESS_KEY_ID` / `MOJIROKU_R2_SECRET_ACCESS_KEY` in
the `signing` environment and in the maintainer's password manager. Without them the release goes to GitHub only, unless
`mojiroku.com` already serves from R2, in which case the release fails rather than leave R2's
`latest.json` on an old version. Dry runs do not upload.
