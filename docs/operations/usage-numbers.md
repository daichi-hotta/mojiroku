# Read usage counts

The mojiroku.com Worker counts downloads and update checks in Workers Analytics
Engine ([ADR-0055](../decisions/ADR-0055_Serve_releases_from_R2_through_mojiroku.com_and_count_downloads_and_update_checks.md), issue #202).
It stores the event, app version, target OS, architecture and a bot flag (0 or 1)
for three months. It stores no IP addresses or identifiers.

## Run a report

1. Create a [custom Cloudflare token](https://dash.cloudflare.com/profile/api-tokens)
   with only **Account → Account Analytics → Read**.
2. Set `CLOUDFLARE_ANALYTICS_TOKEN` to the token and `CLOUDFLARE_ACCOUNT_ID` to the account ID.
3. Run one of these commands.

```bash
scripts/usage-stats.sh            # Last 30 days, excluding likely bots
scripts/usage-stats.sh 7          # Last 7 days
scripts/usage-stats.sh 30 --bots  # Include likely bots
```

The tab-separated columns are `day` (Japan time), `event`, `version` and `count`.

| Event | What it measures |
|---|---|
| `update_check` | Requests to `/updater/latest.json`, roughly one per launch. Versions through v0.9.0 omit the version query and appear as `unknown`. |
| `download` | Visits to `mojiroku.com/download` from the download button or a direct link |
| `dmg_file` | Requests for the disk image from R2. Direct file links and interrupted downloads can cause differences from `download`. |
| `update_file` | Requests for the R2 `.app.tar.gz` during in-app updates |

## Limits

Two launches by one person count twice. Leaving the app open for days counts once.
Counting individuals would require a separate decision about device IDs or accounts
(ADR-0054). Bot detection relies only on User-Agent patterns and can be wrong.
For older assets on GitHub Releases, use the cumulative `download_count`.

The app tests in `eval/app/run.py` and `signed.yml` set `MOJIROKU_NO_UPDATE_CHECK=1`.
The Worker serves probes from `deploy-landing.yml` and `release.yml` without
counting `?v=deploy-check` or `?v=release-check`. Earlier counts include CI launches.
Only those two probes can be identified retrospectively because CI used the released version.
