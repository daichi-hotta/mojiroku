#!/usr/bin/env bash
# mojiroku.com の利用回数（更新確認とダウンロード）を日ごとに出す（Issue #202, ADR-0055）。
#
# 使い方:
#   CLOUDFLARE_ANALYTICS_TOKEN=... scripts/usage-stats.sh            # 直近 30 日、ボットを除く
#   CLOUDFLARE_ANALYTICS_TOKEN=... scripts/usage-stats.sh 7          # 直近 7 日
#   CLOUDFLARE_ANALYTICS_TOKEN=... scripts/usage-stats.sh 30 --bots  # ボットらしいものも含める
#
# トークンは Cloudflare の API トークン（権限 Account > Account Analytics > Read だけ）。
# パスワードマネージャーに置き、実行時に環境変数で渡す（例: 1Password CLI の
#   CLOUDFLARE_ANALYTICS_TOKEN="$(op read "$MOJIROKU_ANALYTICS_TOKEN_REF")"
# で、参照先 op://… は手元の環境変数 MOJIROKU_ANALYTICS_TOKEN_REF に持つ）。読み方は
# docs/operations/usage-numbers.md。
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

# landing/wrangler.jsonc と同じ account ID（秘密ではない）。
account="${CLOUDFLARE_ACCOUNT_ID:-7bf10493dc9115e2aec069dfcdd43f22}"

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
