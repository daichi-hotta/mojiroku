# AGENTS

このリポジトリで作業する AI エージェント（Claude Code / Cursor / Codex など）向けの、
ツール非依存の共通入口。**このファイルが唯一の正本。**
2026-09-19 に `CLAUDE.md` を統合して廃止した。詳細設計は `docs/` を見ること。

## これは何

**ローカル完結・基本無料の「Notion AI ミーティングノート」代替デスクトップアプリ。**
録音/音声ファイル → 文字起こし → 要約・議事録。すべてローカル推論（サーバー維持費 $0）。
北極星と全体計画は [docs/product/roadmap.md](./docs/product/roadmap.md)。

## 最優先ルール：文書とデータの置き場

正本は **repo / GitHub Issues・Projects / ローカル＆配布物** の3層に分かれる。
repo は「全部の家」ではない。

- **repo（ここ）= コード＋確定文書**：`crates/` `frontend/` `src-tauri/` `landing/`
  `workers/` のコード、`docs/`（要件・仕様・設計・運用・ADR）、`LICENSE` / `NOTICE` / `CLA.md`。
- **GitHub Issues / Projects = タスクと進行中の議論**：これからやること、バグ、機能要望、
  設計の検討中スレッド。**確定したら ADR か `docs/` に落とし、Issue からはリンクする。**
- **大容量バイナリは repo に置かない**：モデルは**実行時 DL**
  （`~/Library/Application Support/com.daichi0812.mojiroku/models/`）、sidecar / `.app` /
  `.dmg` は**ビルド成果物**、配布は公開 `mojiroku-releases` の Releases。
  `*.gguf` `*.bin` `*.onnx` `src-tauri/binaries/` は gitignore。
- **このリポジトリは public。運用の固有名は書かない**：秘密の値と会議の中身に加えて、パスワード管理の
  項目名・保管庫・`op://` のパス、手元のパス（`/Users/<名前>/…`）、手元の録音 ID、自前の runner や
  マシン、非公開リポジトリの名前、個人の予定や居場所は、コード・docs・ADR・Issue・PR に書かない。
  手順は「どの環境変数・secret に何を入れるか」までにする。どこに保管するかは非公開の運用メモに置く。
  `scripts/ci/check-pitfalls.sh` が `op://`、手元のパス、mojiroku 以外の `daichi-hotta/` リポジトリ名で落ちる。

→ 迷ったときの決定表：[`docs/README.md`](./docs/README.md)

## アーキテクチャ（案B: Rust 単一ランタイム）

- **デスクトップ**: Tauri v2（`src-tauri/`）
- **フロント**: Vite + React + TS + Tailwind v4（`frontend/`、状態は素の React state。zustand/shadcn は未導入）。Next.js は使わない（ADR-0006）。UI ↔ コアは Tauri の `invoke`/`event`（localhost HTTP は無い）。
- **ML コア**: `crates/mojiroku-core`（UI 非依存・単体テスト可能）
  - STT: `whisper-rs`（whisper.cpp / Metal）
  - 要約: **別バイナリ sidecar** `crates/mojiroku-llm`（llama.cpp / Metal）＋ BYOK（OpenAI/Anthropic, ureq）
  - 話者分離: sherpa-onnx（pyannote seg-3.0 ONNX, torch なし。ADR-0004/0009）
  - VAD: whisper.cpp 内蔵 Silero を `WhisperVadContext` で独立適用
  - 音声デコード: symphonia + rubato（→ 16kHz mono f32）
  - 永続化/検索: `SqliteStore`（rusqlite, WAL, FTS5 trigram。録音/文字起こし/要約/話者/**ジョブ**（v5・ADR-0024））; v6 adds `recordings.mic_offset_ms`, the meeting mic-vs-system start offset (Issue #65)
- **MCP サーバー**: 別バイナリ `crates/mojiroku-mcp`（rmcp stdio）。履歴 DB を read-only で公開し Claude 等から議事録を検索・参照（ADR-0010）。**Since 2026-09-03 it is registered as a Tauri `externalBin` and shipped inside the .app as `Contents/MacOS/mojiroku-mcp`** (Issue #63, PR #64), purely so it gets the same hardened-runtime signing and notarization as the LLM sidecar. The app itself never spawns it: the launcher is the MCP client (Claude Desktop / Claude Code), and the webview holds no shell permission at all (`src-tauri/capabilities/default.json`): only Rust code spawns `mojiroku-llm`, through `ShellExt::sidecar`, which the capability ACL does not gate. Do not remove the `binaries/mojiroku-mcp` entry from `tauri.conf.json`; `docs/guides/mcp.md` points users at the bundled path. `--relay` (ADR-0053 part 2, one Mac only for now) dials out to `workers/mcp-gateway` over a WebSocket. `src/relay.rs` and the gateway's `relay-protocol.ts` are two ends of one protocol: change them together, run the gateway tests with `MOJIROKU_MCP_BIN` set, and never store or log a request or response body on either end.
- **配布**: `mojiroku.com`（Astro → Cloudflare Workers 静的アセット, `landing/`）から **Developer ID 署名+notarization 済み .dmg**（公開 `mojiroku-releases` repo の Releases。ADR-0011/0022）。署名は CI のみ（env 駆動）でローカルビルドは無署名のまま。サーバー費 $0。

## ⚠️ 重要な制約・落とし穴（先に読む）

- **whisper.cpp と llama.cpp は同一バイナリに同居できない**（ggml シンボル衝突。リンクは通るが実行時に whisper が壊れて 0 セグメントになる）。だから要約 llama は `crates/mojiroku-llm` の**別バイナリ sidecar**に分離している（[ADR-0007](./docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)）。`mojiroku-core`（whisper を含む）に llama-cpp-2 を**足さないこと**。
- **whisper-rs の `state.full()` は whisper.cpp 内蔵 VAD をバイパスする**（VAD は `whisper_full` 側にあり `whisper_full_with_state` には無い）。よって VAD は `WhisperVadContext` で speech 区間を抽出 → 無音除去 PCM を whisper に渡し、タイムスタンプを元時刻へ再マッピングする（[ADR-0008](./docs/decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)）。
- **sidecar バイナリはビルド成果物**。`src-tauri/binaries/mojiroku-llm-<triple>` は gitignore。`scripts/build-sidecar.sh`（= `just dev`/`just build` が自動実行）で生成する。Tauri externalBin で `.app` に同梱。The same applies to `src-tauri/binaries/mojiroku-mcp-<triple>` since 2026-09-03: the script builds and places both binaries, and both must exist before `cargo build --workspace` or `tauri build`.
- **モデルは実行時 DL**（`*.gguf`/`*.bin` は gitignore）。保存先は `~/Library/Application Support/com.daichi0812.mojiroku/models/`。whisper large-v3-turbo(547MB) / 要約 Qwen3.5-9B Q4_K_M(5.7GB, 16GB 以上) / Qwen3.5-4B Q4_K_M(2.7GB, それ未満。ADR-0044。Qwen2.5-7B は設定から選べ、手元にある人はそのまま使い続ける) / Silero VAD(864KB)。
  Full Whisper large-v3 q5_0 (1.08 GB) is an explicit offline option in Settings (ADR-0034). Turbo remains the default and is always used by live transcription. `jobs.params.transcription_model` captures the choice at enqueue time; pass it through every offline route, including both meeting tracks. Old settings/jobs default to turbo without a schema migration.
- whisper の**無音ハルシネーション**（「ご視聴ありがとうございました」反復）は VAD で対処済み。Since 2026-09-05 the padded VAD spans are separated by 1 s of silence before whisper sees them (gap-free concatenation made whisper merge utterances and drop short replies), and a VAD result with no speech returns an empty transcript instead of falling back to the raw PCM ([ADR-0031](./docs/decisions/ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md)). Do not lower the Silero thresholds without re-running the silence fixtures in that ADR.
- Very quiet audio receives bounded gain (up to 16x) for **VAD analysis only**; Whisper and diarization still use the original samples. Keep the no-speech result empty. The level estimate ignores digital-silence blocks and resists isolated loud sounds (ADR-0035); `vad_spans_cli` defaults to this preparation and accepts a final `raw` argument for baseline comparisons.
  The live worker skips only all-zero tails when a VAD model is present so quiet speech can reach that preparation; without VAD it retains the RMS 0.001 guard.
  A configured live VAD is mandatory for each inference call (`with_required_vad`): a failed or removed model skips that preview attempt instead of decoding raw audio. Recording continues.
- The transcription language is always `"ja"` or `"en"` (ADR-0051): `effective_transcribe_language` maps an unset, `"auto"` or `"mixed"` value to the app language, and every route snapshots it (`stt_lang` for offline jobs). A meeting starts with it, and `set_meeting_language` or a change in Settings switches the rest of the meeting (ADR-0061). The final transcription follows the saved switches. Settings no longer offers Auto or mixed. Turbo and greedy remain defaults.
  Core still runs jobs queued by older versions with `stt_lang: None` (Auto) or `"mixed"` exactly as queued. `"mixed"` (ADR-0036) is consumed by the core before Whisper parameters are built; never send this marker directly to Whisper. Mixed mode requires successful VAD and offsets both timestamps and progress across windows. Auto and mixed windows choose between Japanese and English probabilities before decoding (ADR-0039).
- Speaker cleanup uses duration to seed anchor groups, then requires at least one second
  of speech and clear voice separation to retain additional brief speakers (ADR-0041).
  Weak individual turns inherit their aggregate cluster's anchor rather than resurrecting
  raw labels. Check both within-speaker consistency and the public brief-speaker suite;
  speaker count alone missed the v0.6.1 fragmentation regression.
  A new brief speaker also needs one turn of at least 1 s, and a cluster of only sub-2 s
  turns must score below the anchor's own short-turn 5th percentile (ADR-0042). A
  one-on-one meeting still produced eight remote speakers under ADR-0041 alone.
  Speaker separation can be re-run on any transcribed recording (Issue #102). For meetings
  only the system track is re-diarized with the saved start offset; `self` segments are
  never reassigned (`merge::reassign_meeting_speakers`).
  Lines whose speaker the user corrected stay on that person (ADR-0060). Code that rewrites
  `segments` must decide what happens to `speaker_corrections`.
- Live translation is an opt-in meeting feature (ADR-0037, updated by ADR-0038), using the separate
  `mojiroku-llm --translate` path with Qwen3.5-9B and `--no-think`. It requires at least 16 GiB
  of detected RAM and its own 5.68 GB cache file; downloading it must not change summary
  selection. Downloads now belong to the app and resume verified partial files (ADR-0038).
  Completed source/translation pairs survive navigation and are saved atomically with the
  recording in SQLite schema v7; final STT does not overwrite them. Keep session/epoch/request
  checks, bounded pending work, and inference cancellation on stop/disable. Live Whisper now reserves the shared heavy-job semaphore atomically;
  release translation's permit only after its child has terminated and been reaped.
- The live transcript of a meeting is saved too (ADR-0048, schema v8 `live_captions`). The live worker keeps every caption in a `LiveCaptionArchive` beside its 80-line display window, under the same IDs as `meeting://live` and `live_translations.source_id`; `stop_and_take` hands it to `stop_meeting_recording`, which saves it in the same transaction as the recording. Final STT and speaker re-runs never touch it, and summaries, search, export and MCP keep using the final transcript only. Rebuild `mojiroku-mcp` with the current core (schema v13 since #355: `recordings.language_switches`; v12 added `action_items.done_at` in #337, v11 `speaker_corrections` in #332, v10 `speaker_rejections` in #227, v9 `speakers.manual` in #260); an older `mojiroku-mcp` refuses a newer DB.
- For Japanese output the summary sidecar blocks every token containing a CJK ideograph outside Windows-31J (simplified Chinese such as 进・报), via a logit bias built from the vocabulary at start-up (ADR-0043). English output and live translation are unchanged. Qwen3.5-4B wrote simplified Chinese in 3/28 gate outputs without it.
- The UI follows the macOS light/dark appearance through one token set in `frontend/src/index.css` (ADR-0045). `designTokens.test.ts` fails on font sizes outside 11/12/13/14/15/18/22 px, ad-hoc `rounded-[Npx]` and hard-coded colours in components. Tailwind v4 inlines `--shadow-*` values at build time, so an appearance-dependent shadow colour must live in a `--mj-shadow-*` variable, not in the shadow token.
- Running jobs stop cooperatively (ADR-0046): a per-job flag bound to the worker thread (`mojiroku_core::cancel`) is checked at every `report_stage` and by the Whisper abort callback. A new heavy stage must go through `report_stage` or call `cancel::check()`, and a job must check the flag again before writing results; otherwise Stop waits for the next boundary or is ignored.
- After a mic or meeting transcription, a background `title` job replaces a default name (「録音」「会議」) using the local summary model only if it is already on disk (ADR-0047). It never sends the transcript to the cloud or starts a download. Title jobs are excluded from recording state (`TITLE_JOB_KIND` in the history row, detail active job and `list_jobs`); keep that exclusion in any new job-state query.
- Two-track meetings drop mic segments that are the remote side leaking into the microphone (ADR-0050): `crosstalk::filter_mic_track` runs between the mic STT and `merge_tracks`, comparing each mic segment's level (its loudest 300 ms) with the system track at `t + mic_offset_ms` and with the owner's level learned from clear own-voice segments. Keep that order and offset convention, keep it best effort, and drop nothing when fewer than three own-voice segments exist. `meeting_cli` and `eval/stt/reference.py` measure it on a private meeting with numbers only.
- LLM プロンプトは **n_batch(2048) ごとに分割して decode** する（長尺会議で `GGML_ASSERT(n_tokens_all <= n_batch)` を踏まないため）。
- whisper の**逐トークンログ flood** がタイムスタンプ的に長尺会議を停滞させる → `WhisperStt::load()` 先頭で `whisper_rs::install_logging_hooks()` を呼んで抑制（ADR-0009）。話者分離のスケーリングは線形（~0.5xRT）。
- **C++ 例外は Rust を素通りしてプロセス abort する**（tokio の catch_unwind に届いた時点で "Rust cannot catch foreign exceptions"。v0.3.0 実機クラッシュ 3 件の根本原因＝高負荷時の bad_alloc 等）。whisper / sherpa-onnx を呼ぶ新経路は**必ず `mojiroku_core::ffi_guard::guard` を通す**こと（C++ 側 try/catch で Err 化。ADR-0021）。あわせて重い ML ジョブ（STT/話者分離/ローカル要約 sidecar）は `commands::acquire_heavy_job` で**アプリ全体 1 本に直列化**（16GB 機のメモリ枯渇→クラッシュ/スワップフリーズ対策）。ライブ文字起こしは重いジョブ中 tick をスキップして譲る。
- **配布は Developer ID 署名+notarization**（v0.4.0〜, ADR-0022）。署名は**CI の env 駆動のみ**（`APPLE_*` 環境変数 → Tauri が一時 keychain 自動作成。conf に signingIdentity は書かない＝ローカル `just build` は無署名で通る）。entitlements は `src-tauri/entitlements.plist`（audio-input のみ。hardened runtime 下でこれが無いとマイク TCC 要求自体が拒否される）。**.dmg は Tauri が notarize しない**ため CI が手動 notarytool+staple。Apple の資格情報は environment `signing`（develop と main だけが使える）の `MOJIROKU_APPLE_*` にあり、PR からは読めない。PR の `build`・`full` モードでは `ci.yml` が ad-hoc 署名の .app を `scripts/ci/check-bundle.sh` で検証する（ADR-0052）。develop への push（`paths-ignore` の対象ファイルだけの変更を除く）とエージェントのマージ後の明示実行では `signed.yml` が本番と同じ署名+公証の .dmg を `scripts/ci/verify-notarized.sh` で確かめ、/Applications に入れて起動し、その .app で app E2E（`eval/app/run.py`。音漏れの除外も含む）を流す（Issue #176）。リリース前に人が Mac で確かめるのは `scripts/ci/release_checks.py` が差分から挙げた項目だけ（docs/operations/release-and-update.md の 3）。Tauri は env 不足だと**警告のみで未署名ビルドを完走する**ため CI 冒頭に secrets 存在チェックあり。旧 v0.3.x（未署名）は「damaged」→ `xattr -dr com.apple.quarantine` が必要だった（ADR-0011、install-macos.md の旧バージョン節）。

## ディレクトリ

```
frontend/                Vite+React UI（features/transcription, summary, history, recording, lib/, stores/）
src-tauri/               Tauri v2 シェル。commands（health/transcribe_file/summarize/録音/履歴）、capabilities/、binaries/(gitignore)
crates/mojiroku-core/    ML コア。audio/ stt/ summarize/(byok) diarization/ vad/ store/(SQLite) models/ pipeline/ merge.rs schemas.rs
crates/mojiroku-llm/     ローカル要約 sidecar（llama.cpp）。stdin=プロンプトファイル, stdout=要約
crates/mojiroku-mcp/     ローカル MCP サーバ（rmcp stdio）。履歴 DB を read-only 公開。MCP クライアントが spawn; bundled as externalBin since 2026-09-03
eval/diarization/        話者分離の品質ゲート用ハーネス（GT + 再現スクリプト。音声・モデルは含まない。ADR-0028）
eval/stt/                Public FLEURS CER/WER harness and greedy/beam-5 comparison (ADR-0033; audio and raw results are ignored); reference.py scores a private meeting against its exported transcript, numbers only
landing/                 配布ランディング（Astro→Cloudflare Workers 静的アセット）。/download・/releases/*・/updater/latest.json は worker/releases.ts（R2、未配置なら Releases へ。ADR-0055）
scripts/build-sidecar.sh mojiroku-llm（triple 名で配置）+ mojiroku-mcp をビルド (both placed as src-tauri/binaries/<name>-<triple>)
docs/                    product/ engineering/ guides/ operations/ release-notes/ decisions/(ADR)。索引は docs/README.md
```

## ビルド・実行

前提: Rust 1.92+, Node 20+, cmake, Xcode（Apple Silicon / Metal）。`just` 推奨（`brew install just`）。

```bash
# 依存
npm install && npm --prefix frontend install

# 開発起動（sidecar ビルド込み）
just dev                 # = bash scripts/build-sidecar.sh && npm run tauri dev
# just が無ければ:
bash scripts/build-sidecar.sh && npm run dev

# 配布バンドル（ローカルは無署名 .app/.dmg。配布用の署名+公証は CI）
just build               # = build-sidecar + npm run tauri build

# 個別
npm --prefix frontend run build   # tsc + vite → frontend/dist
bash scripts/build-sidecar.sh     # ★ cargo build の前に必要（下記）
cargo build --workspace
cargo test --workspace
npm --prefix frontend run e2e     # ブラウザ E2E（偽バックエンドで全画面を Chromium で操作。初回は npx --prefix frontend playwright install chromium）
cargo run --release -p mojiroku-core --example transcribe_cli -- <audio> <models_dir>
```

**clone 直後にいきなり `cargo build --workspace` を叩くと失敗する。** sidecar バイナリ
`src-tauri/binaries/mojiroku-llm-<triple>` はビルド成果物で gitignore されているため、
`resource path binaries/mojiroku-llm-aarch64-apple-darwin doesn't exist` になる。
先に `bash scripts/build-sidecar.sh` を実行する（`just dev` / `just build` は自動実行）。
The same check covers `binaries/mojiroku-mcp-<triple>` since 2026-09-03; the script produces both.

**「ビルドが通る」は作業ツリーではなくコミット対象ツリーで確認する。**
過去に `models/` の gitignore で同名ソースが漏れた前例がある:
`git add -A && git checkout-index -a -f --prefix=/tmp/clean/ && (cd /tmp/clean && cargo build --workspace)`

## 開発フロー・ブランチ戦略

- 機能は `feat/<説明>` → `develop`（`--no-ff`）→ マイルストーンで `main`。詳細は [docs/CONTRIBUTING.md](./docs/CONTRIBUTING.md)。
- `main` は安定版のみ。`develop` が最新の動く状態。**`main` へは必ず PR 経由**（ruleset で強制されている）。直コミットしない。
- コミットは Conventional Commits（`feat(core): ...` / `fix(mojiroku-llm): ...`）。
- **確定した技術判断は `docs/decisions/ADR-NNNN_*.md` に残す**
  （→ [ADR の流儀](./docs/decisions/README.md)）。背景・比較案・判断理由・影響が追える形で書く。
- 設計・運用・再現に関わる確定文書は `docs/` の該当ファイルに置く。**新しいカテゴリを勝手に増やさない。**

## Issue and Project synchronization

- PR creation is not complete until each implementation issue has a native
  **Development** link and its Project status has been checked. Follow
  [the issue/PR workflow](docs/CONTRIBUTING.md#issue-and-project-synchronization).
- Use the browser for native links on `develop` PRs; a `Refs`/`Closes` mention alone
  is insufficient. Search by the exact PR URL, preserve existing links, and verify
  with `python3 scripts/sync_issue_project.py --issue N --pr P`.
- After authorized linking, run the same command with `--apply` and explicit
  `--open-status 'In Progress'` for active work, or `--open-status Todo` for deferred
  work. Closed issues must remain **Done**, including historical link backfills.
- Run the checker again after a merge or an authorized issue closure. A merged PR
  does not establish that acceptance criteria are complete. Never close an issue
  or set open work to Done merely to make its Project status match a merged PR.
- Keep public issue progress/checklists current when reporting work. If the browser
  or Project access is unavailable, report the missing link/status as unfinished.

## Code Review Rules

PR の自動レビュー（Claude のコードレビュー）が読む規則。見出し名は、2026-12-07 に解約した
Codex の仕様に合わせて英語にしたもので、そのまま残している。

ここに書くのは「**壊れ方が静かで、知らないと踏む**」制約だけにする。書式・lint のような
機械的な検査は CI に任せる。内容は上の「重要な制約・落とし穴」と重なるが、
レビューで働かせたいものだけを再掲している。**正本はこのファイルと ADR。**

### ML ランタイムの分離

- `crates/mojiroku-core`（whisper.cpp を含む）に **llama.cpp 系の依存を足さない**。
  ggml のシンボルが衝突し、**リンクは通るのに実行時に whisper が壊れて 0 セグメントになる**。
  安全な道は、要約 LLM を別バイナリ sidecar `crates/mojiroku-llm` の側で動かすこと
  （[ADR-0007](./docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)）。

### C++ FFI の呼び出し

- whisper / sherpa-onnx を呼ぶ経路を新しく足すときは、必ず
  `mojiroku_core::ffi_guard::guard` を通す。C++ 例外は Rust を素通りして**プロセスごと
  abort する**（v0.3.0 の実機クラッシュ 3 件の根本原因）。例外を `Err` に変えられるのは
  C++ 側の try/catch だけで、Rust の `catch_unwind` では捕まらない
  （[ADR-0021](./docs/decisions/ADR-0021_FFI例外シールドと重処理直列化.md)）。
- 重い ML ジョブ（文字起こし・話者分離・ローカル要約）を新しく足すときは、`HEAVY_ML_JOB`
  セマフォでアプリ全体 1 本に直列化する。並走させると 16GB 機でメモリが枯れ、
  クラッシュやスワップ固着になる。**取り方は経路で 2 つに分かれる。**
  Tauri コマンドから直接呼ぶなら `commands::acquire_heavy_job`（待ちを `stage="queued"` の
  進捗イベントで UI に通知する）。バックグラウンドワーカー（`src-tauri/src/jobs.rs`）からなら
  `commands::acquire_heavy_job_permit`（通知は呼び出し側が `job://update` で行うため、
  ヘルパは permit を返すだけ）。**経路に合わない方を使うと、通知が二重になるか消える。**

### 文字起こしの時刻

- whisper-rs の `state.full()` は whisper.cpp 内蔵の VAD を**バイパスする**。
  VAD を働かせるには `WhisperVadContext` で speech 区間を抜き、無音を除いた PCM を
  whisper に渡したうえで、**タイムスタンプを元の時刻へ再マッピングする**
  （[ADR-0008](./docs/decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)）。
  再マッピングを省くと、除いた無音の長さぶん字幕がずれる。

### GitHub Actions（このリポジトリは public）

- `pull_request_target` を使わない。fork のコードを base の secrets 付きで動かすことになり、
  「fork PR から secrets に到達する経路が無い」という前提が壊れる。
- self-hosted runner をこの repo に登録せず、どのワークフローの `runs-on` にも self-hosted の
  ラベルを書かない。fork PR は自分の版のワークフローを動かすので、登録された runner を直接指定
  できる。外部の貢献者への承認ゲートを一度でも通せば、そのマシンで任意のコードが動き、次の job まで
  残るファイルも置ける。GitHub ホストのランナーは public repo では無料なので、移す理由も無い。
- レビュー用ワークフロー（`claude-code-review.yml`）の `anthropics/claude-code-action` には
  `github_token: ${{ secrets.GITHUB_TOKEN }}` を渡し、**Claude GitHub App のトークンに戻さない**。
  App のトークンを使うと、action はワークフローファイルが default branch（`main`）上の版と
  **内容まで一致**していないときに警告だけ出して自ら終了する。`develop` と `main` で中身が
  違うあいだ、全 PR が「job は success なのにレビュー 0 件」という**静かな無効化**に入る
  （2026-08-30 に実際に起きた）。このファイルは private リポジトリにある共有ジョブの丸ごとの
  コピー。public リポジトリは private リポジトリのワークフローを呼べないので、ここだけコピーを
  持つ。直すときは共有ジョブを先に直し、同じ変更をここへ移す。
- **PR の required status check になりうるワークフロー**でジョブを条件付きに飛ばすときは、
  ワークフローレベルの `paths:` / `branches:` ではなく **job レベルの `if:`** で書く。
  前者でスキップされた check はそもそも報告されないため、PR が
  `Waiting for status to be reported` で永久にブロックされる。job レベルの `if:` で
  飛ばした job は success 扱いになる。
  なお push トリガーのデプロイ用ワークフロー（`deploy-landing.yml` など）はこの制約の
  対象外で、ワークフローレベルのフィルタを使ってよい。
- `release.yml` / `signed.yml` / `deploy-landing.yml` の secrets（updater 署名鍵・Apple の資格情報・公開用 PAT・
  Cloudflare トークン）は **job の `env:` に置かず、使う step の `env:` にだけ渡す**。
  あわせて action は**コミット SHA で固定**する（タグやブランチは書き換えられる）。job env だと
  第三者 action や npm / cargo のビルドスクリプトからも読め、どれか 1 つが侵害されると
  正規署名つき・公証済みの悪性アップデートを全利用者に配れる。

## 検証の心構え

- **性能・互換性の前提は断定前に裏取りする。**「動いた」は実音声・実データで確認する。
  過去に「faster-whisper は Apple Metal 対応」という誤った前提で設計しかけた例がある。
- 品質ゲートは実会議で評価する。
- **同じ指摘を 2 回したら、文章の規則ではなく検査にする。** レビューやエージェントへの修正で
  同じことを 2 回以上直したら、`scripts/ci/check-pitfalls.sh` かテストに足し、CI で落ちるようにする。
  自動でマージする PR は文章の規則を読み落としても止まらないが、落ちる検査は読み落とせない
  （Issue #168）。いまの検査: `mojiroku-llm` 以外のクレートが llama.cpp に依存しないこと
  （dev-dependencies を含む）、whisper / sherpa-onnx を直接呼ぶファイルが許可リストの中だけで
  あること、ワークフローに `pull_request_target` が無いこと、`runs-on` が GitHub ホストの
  ラベルそのもの（式はレビュー用ワークフローの 1 つだけ許可）であること、action が
  コミット SHA（docker イメージは digest）で固定されていること。
- **Issue エージェント（`.github/workflows/agent.yml`、Issue #173）。** 協力者（OWNER / MEMBER /
  COLLABORATOR）が書いた Issue に `agent:auto` が付くと、Claude が実装して `agent/issue-<番号>` から
  `develop` への PR を作る。付けられるのは書き込み権限のある人か、新しい Issue を読む triage ジョブで、
  実機が要るものには `needs-device` を付けて動かさない。CI が落ちたときと、Claude のレビューが指摘を
  残したときは、CI とレビューの両方が終わってから、合わせて 3 回まで直す。それでも残れば `agent:blocked` を
  付けて人に戻す。誰の文章を読ませるかは `scripts/agent/gate.py` と `context.py` が
  決め、テストがある。触らせない場所（`protected_paths`）と差分の上限は `scripts/agent/policy.json` にあり、
  実行のたびに `scripts/agent/check_diff.py` が確かめて、破れば止める。
  Issue のイベントは `main` のワークフローを動かすので、変更は `main` に入ってから効く。
  CI と Claude のレビューが通ると、`scripts/agent/merge_gate.py` が ADR-0049 の条件（`develop` 宛て、
  300 行以下、触らせない場所なし、`needs-device` なし、全チェック成功、レビューの 👍）を表にして PR に載せ、
  すべて満たすときだけ `develop` にマージする（`main` には決してしない）。Issue は閉じない。
  リポジトリ変数 `AGENT_AUTO_MERGE` を `off` にすると全部止まる。
- **画面や操作を足したら `frontend/e2e/feature-map.json` にも足す。** 地図の機能ごとに Playwright の
  テストが 1 本でき、偽のバックエンド（`frontend/e2e/fake-backend.ts`）を相手に Tauri なしで動く
  （Issue #172）。`invoke` するコマンドを増やしたら偽のバックエンドにも応答を足す。足さないと
  `npm test` が落ちる。メニューバー・通知・マイクのようなブラウザから届かない部分は対象外。

## 現在地と次

- 完了: scaffold → 1a 文字起こし → 1b 要約（sidecar+BYOK）→ VAD → **1c マイク録音+履歴/FTS5検索（beta-1）** → **Phase 2 話者分離（ADR-0009）** → **Phase 3 MCP サーバー（ADR-0010）** → **Phase 4 配布: `mojiroku.com` 公開（ADR-0011）** → **Phase 5 UI 刷新 ＋ アプリ内アップデート（Tauri v2 updater）＋ 自動リリースCI（ADR-0020）** → **Apple Developer ID 署名+notarization 導入（2026-07, ADR-0022）** → **日英2言語対応（2026-07-04, landing `/en/` + アプリ UI 辞書 `frontend/src/i18n`（ja が形の正）+ コンテンツ言語 settings.language/transcribe_language + エラーキー化。⚠️ EN landing の公開は英語対応アプリのリリースと同時）**。
- 配布ゲート実機（macOS 26）: 署名版は quarantine 付き DL を**警告なしダブルクリック起動できることを v0.4.0 で実機確認済み**（spctl「Notarized Developer ID」accepted）。旧未署名版は「damaged」→ `xattr` で起動だった。
- **自動リリース稼働中（[ADR-0020](./docs/decisions/ADR-0020_自動リリースパイプライン.md)）**: `src-tauri/tauri.conf.json` の `version` を上げて main にマージ（PR 経由）すると `.github/workflows/release.yml`（gate=ubuntu → build-publish=**macos-26**）が .app/.dmg をビルド→Apple 署名+notarization→minisign/Apple 両署名の fail-closed 検証→公開 `mojiroku-releases` に Release→`mojiroku.com/updater/latest.json`（landing Worker プロキシ）が latest を動的配信。**v0.4.0（2026-07-03）で publish まで含む完全自動リリースを実証済み**（PAT write 付与済み。0.2.0→0.3.0 のアプリ内更新 E2E は 2026-06-30 実証）。手順は [docs/operations/release-and-update.md](./docs/operations/release-and-update.md)。
- 次: ベータテスターに**配って実会議で品質ゲート評価**（話者分離/要約の質）→ フィードバック反復。署名+公証は導入済み（ADR-0022）なので非技術ユーザーにもそのまま配れる。
- 進捗の正は [docs/product/roadmap.md](./docs/product/roadmap.md)。

## ライセンス

本プロジェクトは **AGPL-3.0-or-later**。コードを提供する場合は
[`CLA.md`](./CLA.md) への同意が必要になる。判断の経緯は
[ADR-0027](./docs/decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md)。

生成したコードに第三者のコードを含める場合は、そのライセンスを [`NOTICE`](./NOTICE) に
追記できる形で明示すること。**ライセンス不明のコードを持ち込まない。**

## 詳細ルール

- [`docs/CONTRIBUTING.md`](./docs/CONTRIBUTING.md) — ブランチ / コミット / タグ / PR の規約
- [`docs/README.md`](./docs/README.md) — 文書の置き場の決定表
- [`docs/decisions/README.md`](./docs/decisions/README.md) — ADR の流儀と一覧
