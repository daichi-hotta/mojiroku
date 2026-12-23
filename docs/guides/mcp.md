# mojiroku MCP サーバー（ローカル議事録を Claude から検索・参照）

`mojiroku-mcp` は、mojiroku が保存したローカル議事録（録音→文字起こし→要約／話者分離）を
**MCP（Model Context Protocol）** 経由で Claude Desktop / Claude Code に公開する stdio サーバーです。
履歴 DB を**読み取り専用**で開くだけで、ローカル完結・$0・ネットワーク不要。設計は [ADR-0010](../decisions/ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md)。

## 公開ツール

| ツール | 引数 | 返すもの |
|---|---|---|
| `search_meetings` | `query`（文字列） | 全文検索のヒット（タイトル / 日時 / スニペット / `recording_id`） |
| `list_recent_meetings` | `limit`（省略時 20） | 最近の会議メタ（`recording_id` / タイトル / 日時 / 長さ） |
| `get_meeting` | `recording_id`, `include_transcript`（省略時 false） | 要約・メタ・話者。やることには済みかどうか（`done`）も付く。`include_transcript=true` で逐語全文も |
| `list_open_todos` | `limit`（省略時 50） | 全部の会議の、まだ済みにしていないやること（新しい会議が先）と、その総数（`total`） |
| `get_series_digest` | `recording_id`（定例のどれか 1 回） | 題名が回数や日付だけ違う会議を 1 つの定例とみなし、新しい 12 回の決まったことと、済みにしていないやること。`total` は定例の全部の回数。ほかの回が無いときと、題名が「会議」のような既定のままのときや「Zoom」のような録音アプリのファイル名のときは 0 |

## 使うバイナリ

**`mojiroku-mcp` は `.app` に同梱されている。**別途ビルドは要らない。

```
/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp
```

署名・公証はアプリ本体と同じ経路で済んでいるので、Gatekeeper の `xattr` 回避も不要。
アプリを更新すればこのバイナリも一緒に更新される。パスは固定なので設定を書き直す必要はない。

⚠️ **v0.5.4 以前の `.app` には入っていない。**古い版を使っている場合はアプリを更新する。

DB パスは既定で `~/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db` を見るため、
通常は指定不要。別パスを使う場合だけ `--db <path>` 引数か環境変数 `MOJIROKU_DB` で渡す。

### 開発者向け: ソースからビルドする

repo を clone して開発する場合は `scripts/build-sidecar.sh`（`just dev` / `just build` から自動で呼ばれる）が
`target/release/mojiroku-mcp` を作る。同梱版の代わりにこちらを指定してもよい。

```bash
cargo build --release -p mojiroku-mcp
echo "$(pwd)/target/release/mojiroku-mcp"
```

`mojiroku-mcp` は `mojiroku-core` に依存するため、ソースからのビルドには whisper.cpp の C++ ビルド環境
（cmake / Xcode）と sherpa-onnx の prebuilt ライブラリ取得（初回は要ネット）が要る。
**議事録を読むためだけに他のマシンでこれを揃えるのは重い**ので、同梱版を使うこと。

## Claude Desktop・Claude Code につなぐ

アプリの **設定 › 連携 › Claude** から、どちらも数クリックでつなげる（[ADR-0053](../decisions/ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md)）。

- **Claude Desktop**: 「連携する」を押すと、Claude Desktop の設定ファイルに同梱版の `mojiroku-mcp` が
  登録される。Claude Desktop を再起動すると、ツール一覧に mojiroku の 5 ツールが現れる。「解除」で外れる。
  ほかの MCP サーバーの設定はそのまま残る。
- **Claude Code**: 表示されたコマンドを「コピー」してターミナルで 1 回実行する。登録後、`/mcp` で
  サーバーが connected になり、5 ツールが見えれば成功。

### 手で登録する場合

Claude Code:

```bash
# 既定 DB パスを使う場合（推奨）
claude mcp add mojiroku /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp

# DB パスを明示する場合
claude mcp add mojiroku -- /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp \
  --db "$HOME/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db"
```

Claude Desktop は `~/Library/Application Support/Claude/claude_desktop_config.json` に追記する:

```json
{
  "mcpServers": {
    "mojiroku": {
      "command": "/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp"
    }
  }
}
```

DB パスを明示するなら `"args": ["--db", "/Users/<you>/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db"]`
を足す（アプリの「連携し直す」は `args` を残す）。保存して Claude Desktop を再起動する。

## 使い方の例

- 「先週の MVP ミーティングで決まったことは？」→ `search_meetings` で探し、`get_meeting` で要約・決定事項を引く。
- 「まだ終わっていないやることは？」→ `list_open_todos` で全部の会議からまとめて引く。
- 「週次定例でこれまでに決まったことは？」→ `search_meetings` で 1 回分を探し、`get_series_digest` で定例全体を引く。
- 「あの会議の◯◯さんの発言を確認したい」→ `get_meeting` を `include_transcript=true` で全文取得。

## claude.ai（Web / モバイル）から使う

claude.ai からは、まだ一般の利用者は使えません。mojiroku のアカウントを持つ人向けに、
mojiroku が運用する中継を用意する計画です（[ADR-0053](../decisions/ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md)）。
いま `mojiroku-mcp --http` と `workers/mcp-gateway/` は、開発者 1 人向けの構成です
（設計は [ADR-0025](../decisions/ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開.md)）。
`mojiroku-mcp --relay` は、この中継を開発者 1 人で試すためのものです。

## 注意

- stdio では **stdout が JSON-RPC チャネル**。サーバーは診断・ログを **stderr** にのみ出す（stdout を汚さない）。
- 読み取り専用。議事録の作成・編集はアプリ本体で行う（MCP からは書き込めない）。
- アプリ起動の有無に関係なく動く（履歴 DB は永続。WAL で並行読み取り可）。
