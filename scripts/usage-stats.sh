#!/usr/bin/env bash
# Daily update checks and downloads (#202, ADR-0055), and visits per ?ref= link (ADR-0075).
#
# Run scripts/usage-stats.sh [days] [--links] [--bots]. Defaults to 30 days without bots.
#
# Set CLOUDFLARE_ANALYTICS_TOKEN with Account Analytics Read only and CLOUDFLARE_ACCOUNT_ID. See
# docs/operations/usage-numbers.md.
#
# TSV columns are day (JST), event, version and count. With --links they are link, visits and
# downloads over the whole period. Counts represent events, not people (ADR-0055).
set -euo pipefail

days=30
bots=""
links=""
for arg in "$@"; do
  case "$arg" in
    --bots) bots=1 ;;
    --links) links=1 ;;
    -*) echo "The only options are --links and --bots. Received: $arg" >&2; exit 2 ;;
    *) days="$arg" ;;
  esac
done
if ! [[ "$days" =~ ^[0-9]{1,3}$ ]] || (( days < 1 || days > 92 )); then
  echo "Choose 1 to 92 days. Analytics Engine keeps three months of data. Received: $days" >&2
  exit 2
fi
: "${CLOUDFLARE_ANALYTICS_TOKEN:?CLOUDFLARE_ANALYTICS_TOKEN is required. See docs/operations/usage-numbers.md}"
: "${CLOUDFLARE_ACCOUNT_ID:?CLOUDFLARE_ACCOUNT_ID is required. See docs/operations/usage-numbers.md}"
account="$CLOUDFLARE_ACCOUNT_ID"
if ! [[ "$account" =~ ^[0-9a-f]{32}$ ]]; then
  echo "CLOUDFLARE_ACCOUNT_ID must contain 32 hexadecimal digits: $account" >&2
  exit 2
fi

filter=""
if [[ -z "$bots" ]]; then
  filter="AND blob5 = '0'"
fi

if [[ -n "$links" ]]; then
  # "-" collects the downloads without a link. Visits without a link are not counted at all.
  header=$'link\tvisits\tdownloads'
  sql="SELECT if(blob6 = '', '-', blob6) AS link, sumIf(_sample_interval, blob1 = 'visit') AS visits, sumIf(_sample_interval, blob1 = 'download') AS downloads
FROM mojiroku_usage
WHERE timestamp > NOW() - INTERVAL '${days}' DAY AND blob1 IN ('visit', 'download') ${filter}
GROUP BY link
ORDER BY visits DESC, downloads DESC
FORMAT TabSeparated"
else
  header=$'day\tevent\tversion\tcount'
  sql="SELECT formatDateTime(timestamp, '%Y-%m-%d', 'Asia/Tokyo') AS day, blob1 AS event, blob2 AS version, SUM(_sample_interval) AS count
FROM mojiroku_usage
WHERE timestamp > NOW() - INTERVAL '${days}' DAY ${filter}
GROUP BY day, event, version
ORDER BY day, event, version
FORMAT TabSeparated"
fi

printf '%s\n' "$header"
curl -sS --fail-with-body \
  "https://api.cloudflare.com/client/v4/accounts/${account}/analytics_engine/sql" \
  --header "Authorization: Bearer ${CLOUDFLARE_ANALYTICS_TOKEN}" \
  --data-binary "$sql"
