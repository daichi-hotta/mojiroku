# docs

`docs/` は、このプロジェクトの文書を整理するためのディレクトリです。
要件、設計、運用ルール、意思決定など、継続的に参照したい文書をここに配置します。

## ファイル構成

文書は読み手と用途でサブフォルダに分ける。`CONTRIBUTING.md` だけは GitHub が自動で
案内できるよう `docs/` 直下に置く。

```
docs/
├── README.md                  この索引と「どこに何を置くか」
├── CONTRIBUTING.md            開発フロー・ブランチ運用・コミット/タグ/PR 規約
├── product/                   何を・なぜ作るか
│   ├── roadmap.md             背景・北極星・ベータ・フェーズ（進捗の正）
│   └── requirements.md        課題整理・要件定義
├── engineering/               どう作るか
│   ├── spec.md                技術仕様（IPC・データモデル・パイプライン等の §）
│   └── architecture.md        構成・データフロー・コンポーネント責務
├── guides/                    使う人向けの手順
│   ├── install-macos.md       .dmg の macOS インストール手順
│   └── mcp.md                 MCP サーバーの設定・公開ツール・リモート MCP
├── operations/                リリースと運用
│   └── release-and-update.md  自動リリース・アプリ内アップデート（Tauri v2 updater）・Secrets・E2E
├── release-notes/             バージョンごとのリリースノート（`v<version>.md`）
├── decisions/                 ADR（採用/不採用の確定判断。`ADR-NNNN_*.md`）
└── images/                    文書から参照する画像
```

### 新しい文書の置き場

| 書きたいもの | 置く場所 |
|---|---|
| 目的・スコープ・要件の変更 | `product/` |
| 仕様・設計（コードに同期する分） | `engineering/` |
| 利用者・導入者向けの手順 | `guides/` |
| リリース・配布・インフラの運用手順 | `operations/` |
| リリースノート | `release-notes/v<version>.md`（`scripts/release-notes.sh` が Release 本文に使う） |
| 確定した技術判断 | `decisions/ADR-NNNN_*.md` と `decisions/README.md` の一覧 |
| 文書の画像 | `images/` |

## どこに何を置くか（3層モデル）

mojiroku の文書・データは **GitHub repo（ここ）/ GitHub Issues・Projects / ローカル＆配布物**
の3層に分かれる。「ある文書/データをどこに置くか」を迷ったら、まずタイブレーカーで判定する。

> **タイブレーカー（迷ったらこの順で判定）**
> 1. **小さく diff できる**テキスト/設定・**確定した**設計や判断 → **repo**（この `docs/` かコード）
> 2. **大容量バイナリ**（モデル・配布物）→ **repo に置かない**（実行時 DL / ビルド成果物 / 公開 Releases）
> 3. **これからやること・進行中の議論** → **GitHub Issues / Projects**

### 配置の決定表

| 内容 | 正本（置き場所） | 補足 |
|---|---|---|
| コード・設定（`crates/` `frontend/` `src-tauri/` `landing/`・`tauri.conf.json` 等） | repo | |
| 背景・目的・ロードマップ | repo `docs/product/roadmap.md` | 進捗の正 |
| 要件定義 | repo `docs/product/requirements.md` | |
| 仕様・アーキ設計 | repo `docs/engineering/spec.md` / `docs/engineering/architecture.md` | コードに同期する分 |
| 運用手順・配布・更新・コントリビュート | repo `docs/CONTRIBUTING.md` / `docs/guides/install-macos.md` / `docs/operations/release-and-update.md` | リリースノートは `docs/release-notes/` |
| 技術判断（ADR・commit に紐づく確定判断） | repo `docs/decisions/` | `ADR-NNNN_*.md` |
| 品質ゲートの評価ハーネス（話者分離の A/B 等） | repo `eval/` | 例: `eval/diarization/`。**音声・モデル・生成物は含めない**（結果の正本は ADR） |
| 利用者向けの手順・参照（MCP 等） | repo `docs/guides/` | 例: `docs/guides/mcp.md` |
| ライセンス・帰属表示 | repo `LICENSE` / `NOTICE` / `CLA.md` | [ADR-0027](decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) |
| タスク・バグ・機能要望 | **GitHub Issues** | 横断ビューは GitHub Projects |
| 進行中の設計議論 | **GitHub Issues / PR** | 確定したら ADR か `docs/` に落とす |
| 推論モデル（whisper / 要約 / VAD / 話者分離） | **実行時 DL**（`~/Library/Application Support/com.daichi0812.mojiroku/models/`） | `*.gguf` `*.bin` `*.onnx` は gitignore |
| sidecar / `.app` / `.dmg` | **ビルド成果物 / 公開 Releases** | `src-tauri/binaries/` は gitignore。配布は `mojiroku-releases` |

> 確定前の走り書きや個人的な作業メモは repo に持ち込まない。**確定した判断だけ**が
> ADR か `docs/` に降りてくる。

## 用語

- **dev-hub**: 作者の個人リポジトリ群の呼称。`docs/product/requirements.md` と初期の ADR
  （0001 / 0002 / 0003 / 0006）で「他プロダクトの前例」を指す文脈に出てくる。
  mojiroku 自体の構成要素ではない。
