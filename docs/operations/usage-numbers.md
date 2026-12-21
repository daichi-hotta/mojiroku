# 利用回数の読み方

mojiroku.com の Worker は、更新確認とダウンロードの回数を Workers Analytics Engine に数えている
（[ADR-0055](../decisions/ADR-0055_Serve_releases_from_R2_through_mojiroku.com_and_count_downloads_and_update_checks.md)、Issue #202）。
保存するのはイベント・アプリの版・OS ターゲット・アーキテクチャ・ボット判定の 0/1 だけで、
IP アドレスや識別子は持たない。データは 3 か月で消える。

## 出し方

1. Cloudflare の [API トークン](https://dash.cloudflare.com/profile/api-tokens)を
   **Create Custom Token** で作る。権限は *Account / Account Analytics / Read* だけ。
   パスワードマネージャー（1Password）に保存する。
2. 実行する。トークンは環境変数で渡す。1Password CLI なら、項目の参照（`op://…`）を
   手元の環境変数 `MOJIROKU_ANALYTICS_TOKEN_REF` に入れておき、次のように読む
   （保管庫や項目の名前はリポジトリに書かない）。

   ```bash
   export CLOUDFLARE_ANALYTICS_TOKEN="$(op read "$MOJIROKU_ANALYTICS_TOKEN_REF")"
   scripts/usage-stats.sh        # 直近 30 日、ボットらしいものを除く
   scripts/usage-stats.sh 7      # 直近 7 日
   scripts/usage-stats.sh 30 --bots
   ```

   出力は TSV（`day` `event` `version` `count`）。`day` は日本時間の日付。

## イベントの意味

| event | 何の回数か | 読み方 |
| --- | --- | --- |
| `update_check` | アプリが `/updater/latest.json` を取った回数 | アプリは起動のたびに 1 回確かめるので、**ほぼ起動回数**。`version` で使われている版の分布が見える。`unknown` はクエリを送らない古い版（v0.9.0 以前） |
| `download` | `mojiroku.com/download` が押された回数 | 新規ダウンロードの入口。サイトのボタンはここを指す |
| `dmg_file` | R2 の `.dmg` が実際に取られた回数 | `download` の後に続く。差はリンク直打ちや途中で止まったもの |
| `update_file` | R2 の `.app.tar.gz` が取られた回数 | アプリ内アップデートを実行した回数 |

`version` が `deploy-check` / `release-check` の `update_check` は、`deploy-landing.yml` と `release.yml` が確かめに来たもの。数えるときは除く。

## 注意

- **人数ではない。** 1 人が 2 回起動すれば 2、開いたまま何日も使えば 1。人数を数えるには
  端末ごとの ID かアカウント（ADR-0054）が要り、別の判断になる。
- ボット判定は User-Agent の形だけで見ている。完全ではない。
- R2 から配る前の版（GitHub Releases の asset）の回数は、これまでどおり GitHub の
  `download_count`（累計のみ）で見る。
