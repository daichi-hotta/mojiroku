# Read usage counts

The mojiroku.com Worker counts downloads and update checks in Workers Analytics
Engine ([ADR-0055](../decisions/ADR-0055_Serve_releases_from_R2_through_mojiroku.com_and_count_downloads_and_update_checks.md), issue #202).
It stores the event, app version, target OS, architecture, a bot flag (0 or 1) and
the name of the link (see below) for three months. It stores no IP addresses or
identifiers.

## Run a report

1. Create a [custom Cloudflare token](https://dash.cloudflare.com/profile/api-tokens)
   with only **Account → Account Analytics → Read**.
2. Set `CLOUDFLARE_ANALYTICS_TOKEN` to the token and `CLOUDFLARE_ACCOUNT_ID` to the account ID.
3. Run one of these commands.

```bash
scripts/usage-stats.sh            # Last 30 days, excluding likely bots
scripts/usage-stats.sh 7          # Last 7 days
scripts/usage-stats.sh 30 --bots  # Include likely bots
scripts/usage-stats.sh 7 --links  # Visits and downloads per link, last 7 days
```

The tab-separated columns are `day` (Japan time), `event`, `version` and `count`.

| Event | What it measures |
|---|---|
| `update_check` | Requests to `/updater/latest.json`, roughly one per launch on the Mac. Windows builds do not check (ADR-0087). Versions through v0.9.0 omit the version query and appear as `unknown`. |
| `download` | Visits to `mojiroku.com/download` from the download button or a direct link |
| `dmg_file` | Requests for the disk image from R2. Direct file links and interrupted downloads can cause differences from `download`. |
| `update_file` | Requests for the R2 `.app.tar.gz` during in-app updates |
| `visit` | Visits to the site through a link with `?ref=`. Other visits are only in Cloudflare Web Analytics. |

## See which link brought visitors

Put a name at the end of every link you post
([ADR-0075](../decisions/ADR-0075_Count_which_link_brought_a_visitor_from_a_name_in_the_link.md)):

| Where | Link |
|---|---|
| A Zenn article | `https://mojiroku.com/?ref=zenn` |
| A post on X | `https://mojiroku.com/?ref=x-0112` (one name per post, here by date) |
| r/macapps | `https://mojiroku.com/en/?ref=reddit-macapps` |
| Show HN | `https://mojiroku.com/en/?ref=hn` |
| Straight to the download | `https://mojiroku.com/download?ref=zenn-dl` (a name of its own) |

- A new name needs no change in the code. Use up to 32 letters, digits, `.`, `_` or `-`. Capital
  letters are stored as small ones, and any other name is stored as `other`.
- A name stands for a place or a post. Never give one person a name of their own: the privacy policy
  promises this.
- `--links` prints the columns `link`, `visits` and `downloads`. The row `-` holds the downloads
  without a name.
- The downloads of a link to the site are a lower limit. Someone who reads a post on a phone and downloads later
  on a Mac, or who reloads or changes the page first, is in the row `-`. A browser that blocks
  scripts is not counted as a visit.
- A link straight to the download has no visits, and its downloads can be too high: programs that
  fetch a preview of the link count as well, unless they look like a bot.

## Limits

Two launches by one person count twice. Leaving the app open for days counts once.
Counting individuals would require a separate decision about device IDs or accounts
(ADR-0054). Bot detection relies only on User-Agent patterns and can be wrong.
For older assets on GitHub Releases, use the cumulative `download_count`.

The app tests in `eval/app/run.py` and `signed.yml` set `MOJIROKU_NO_UPDATE_CHECK=1`.
The Worker serves probes from `deploy-landing.yml` and `release.yml` without
counting `?v=deploy-check` or `?v=release-check`. Earlier counts include CI launches.
Only those two probes can be identified retrospectively because CI used the released version.
