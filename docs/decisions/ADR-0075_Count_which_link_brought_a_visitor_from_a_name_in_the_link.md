# ADR-0075: Count which link brought a visitor from a name in the link

- Date: 2026-12-25
- Status: Accepted (@daichi-hotta asked for this on 2026-12-25)
- Related: Issue #249 (weekly posts), #251 (developer launch),
  [ADR-0055](ADR-0055_Serve_releases_from_R2_through_mojiroku.com_and_count_downloads_and_update_checks.md)
  (counts in Analytics Engine)

## Context

Posts about mojiroku go to several places, and nothing tells which of them brings downloads. The counts of
ADR-0055 hold only the event and the version. Cloudflare Web Analytics
[drops query strings](https://developers.cloudflare.com/web-analytics/faq/) and has no custom events. It
does show the referring host, but not the single post, and nothing for a link opened from an app that
sends no referrer. It cannot connect a visit to a download either.

The privacy policy promises no cookies, no identifier and no IP address, and this has to stay true.

## Decision

- **A posted link carries a name:** `https://mojiroku.com/?ref=zenn`. The names are free, so a new post
  needs no deploy.
- **The page reports the visit.** `landing/src/lib/ref.ts` sends one `POST /arrival?ref=zenn`, adds the
  name to the download links of the page, and clears the query of the address. A reload or a copied address
  is therefore not counted under the name again.
- **The Worker counts.** `/arrival` writes the new event `visit`, and `/download` writes the name with
  its event. Both use the new field `blob6`, which is empty without a name. A name that is not 1-32
  characters of `[0-9A-Za-z._-]` is stored as `other`.
- **A visit without a name sends nothing.** Cloudflare Web Analytics already counts page views.
- **The name is kept nowhere in the browser:** no cookie, no `localStorage`. It is gone when the page is
  closed.
- `scripts/usage-stats.sh --links` prints visits and downloads per name.

The redirect from the Japanese to the English page passes the name on, and only the English page
reports the visit.

## Alternatives

| Alternative | Why not |
| --- | --- |
| Short links such as `/go/zenn` that redirect | Communities prefer the real address over a redirect, and link previews and crawlers follow redirects, so they would count as visits more often. |
| Send the home page through the Worker and count there | Every visit would need the Worker, and the page would be down when the free 100,000 requests a day are used up. Crawlers would count too. |
| `utm_source` | Common filter lists take it out of links. |
| A fixed list of names in the code | Every new post would need a release of the site. |
| Keep the name in `localStorage` until the download | Would find more downloads, but it stores something about the visitor, and the policy would have to say so. |
| Another analytics service | One more company that receives data about visitors. |

## Consequences

- The privacy policy (Japanese and English) names the new count and says that the records are kept for
  three months.
- The downloads per name are a lower limit for links to the site. Someone who sees a post on a phone and
  downloads on a Mac later has no name. For a link straight to `/download` they can be too high, because
  the Worker counts every request there, link previews included. Such a link gets a name of its own.
- Anyone can send a made-up name or a false visit, as with the other counts. The numbers show the
  direction and are no proof.
- Because the names are free, only a rule keeps them from standing for one person. It is written in the
  policy and in `docs/operations/usage-numbers.md`.
