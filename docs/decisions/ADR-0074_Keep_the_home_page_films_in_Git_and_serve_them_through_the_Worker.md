# ADR-0074: Keep the home page films in Git and serve them through the Worker

- Date: 2026-12-25
- Status: Accepted (@daichi-hotta chose real films over drawn scenes for the home page on 2026-12-24)
- Related: Issue #480, PR #516,
  [ADR-0055](ADR-0055_Serve_releases_from_R2_through_mojiroku.com_and_count_downloads_and_update_checks.md)
  (releases in R2)

## Context

The home page shows six short films of the app, in Japanese and English, each in a wide cut and in a
tall one for phones. With two pictures per cut this is 72 files and about 16 MB. The largest film has
1.4 MB. `docs/README.md` keeps large binaries out of Git.

Cloudflare static assets ignore the `Range` header and answer every request with the whole file and
status 200. Safari asks for the first two bytes of a video and does not play it without a 206 answer.

## Decision

- **The films are in Git, in `landing/src/films/`.** Astro puts a hash of the content into each file
  name, so browsers may keep a film for good and a new film never mixes with an old page.
- **Requests for `/_astro/*.mp4` go through the Worker.** `landing/worker/films.ts` takes the file from
  the static assets and cuts out the range. Pictures, scripts and styles still skip the Worker.

## Alternatives

| Alternative | Why not |
| --- | --- |
| Films in R2, like the releases | R2 can answer ranges, but the films belong to one version of the page. They would need their own upload, names and clean-up, and a preview of a branch would miss them. |
| Git LFS | One more tool for everyone who clones the repository, for 16 MB. |
| A video service | Visitors would load from another company, which the privacy policy would have to name. |
| Animated WebP or GIF | Several times larger, and without a pause button. |

## Consequences

- A clone grows by about 16 MB, and by the size of every film that is replaced later. Replace films
  together, and move them to R2 if they change often.
- Every request for a film counts as a Worker request. A visitor who sees the whole page needs six
  films, and Safari asks for each one in several parts.
- The Worker reads a whole film into memory to cut a range. This is fine for a few MB. Longer videos
  need another way.
- The answer to Safari is tested with range requests, not yet in Safari itself.
