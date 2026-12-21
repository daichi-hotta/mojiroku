#!/usr/bin/env bash
# mojiroku.com の利用回数（更新確認とダウンロード）を日ごとに出す（Issue #202, ADR-0055）。
#
# 使い方:
#   scripts/usage-stats.sh            # 直近 30 日、ボットを除く
#   scripts/usage-stats.sh 7          # 直近 7 日
#   scripts/usage-stats.sh 30 --bots  # ボットらしいものも含める
#
# 環境変数（どちらも必須）:
#   CLOUDFLARE_ANALYTICS_TOKEN  Cloudflare の API トークン（権限 Account > Account Analytics > Read だけ）
#   CLOUDFLARE_ACCOUNT_ID       Cloudflare の account ID
# 読み方は docs/operations/usage-numbers.md。
#
# 出力は TSV: day（日本時間の日付）, event, version, count。数は「回数」で人数ではない（ADR-0055）。
set -euo pipefail

days="${1:-30}"
bots="${2:-}"
if ! [[ "$days" =~ ^[0-9]{1,3}$ ]] || (( days < 1 || days > 92 )); then
  echo "days は 1〜92（Analytics Engine の保持は 3 か月）: $days" >&2
  exit 2
fi
if [[ -n "$bots" && "$bots" != "--bots" ]]; then
  echo "2 つ目の引数は --bots だけ: $bots" >&2
  exit 2
fi
: "${CLOUDFLARE_ANALYTICS_TOKEN:?CLOUDFLARE_ANALYTICS_TOKEN を設定する（docs/operations/usage-numbers.md）}"
: "${CLOUDFLARE_ACCOUNT_ID:?CLOUDFLARE_ACCOUNT_ID を設定する（docs/operations/usage-numbers.md）}"
account="$CLOUDFLARE_ACCOUNT_ID"
if ! [[ "$account" =~ ^[0-9a-f]{32}$ ]]; then
  echo "CLOUDFLARE_ACCOUNT_ID は 32 桁の 16 進: $account" >&2
  exit 2
fi

filter=""
if [[ -z "$bots" ]]; then
  filter="AND blob5 = '0'"
fi

sql="SELECT formatDateTime(timestamp, '%Y-%m-%d', 'Asia/Tokyo') AS day, blob1 AS event, blob2 AS version, SUM(_sample_interval) AS count
FROM mojiroku_usage
WHERE timestamp > NOW() - INTERVAL '${days}' DAY ${filter}
GROUP BY day, event, version
ORDER BY day, event, version
FORMAT TabSeparated"

printf 'day\tevent\tversion\tcount\n'
curl -sS --fail-with-body \
  "https://api.cloudflare.com/client/v4/accounts/${account}/analytics_engine/sql" \
  --header "Authorization: Bearer ${CLOUDFLARE_ANALYTICS_TOKEN}" \
  --data-binary "$sql"
