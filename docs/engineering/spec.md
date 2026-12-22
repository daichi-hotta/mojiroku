# mojiroku 仕様書（技術仕様）

> ステータス: ドラフト（初版） / 最終更新: 2026-06-24
> 関連: [要件定義書](../product/requirements.md) ・ [アーキテクチャ](./architecture.md) ・ [ADR](../decisions/)
> アーキテクチャは **案B（Rust 単一ランタイム）**。Python / サイドカー / localhost HTTP は一切持たない。

---

## 1. システム構成図

```
┌──────────────────────────────────────────────────────────┐
│  Tauri v2 デスクトップアプリ (mojiroku)                     │
│  ┌───────────────┐   invoke / event   ┌─────────────────┐ │
│  │ Vite + React  │◄──────────────────►│ Rust コア        │ │
│  │ UI (静的出力)  │  (IPC, HTTP なし)   │ ・Tauri commands │ │
│  └───────────────┘                    │ ・音声取り込み    │ │
│                                       │ ・ML パイプライン │ │
│   全 ML を in-process / Rust で実行 ──►│  whisper-rs      │ │
│   (サイドカーなし・localhost なし)      │  sherpa-onnx-rs  │ │
│                                       │  llama-cpp-2     │ │
│                                       └────────┬─────────┘ │
└────────────────────────────────────────────────┼──────────┘
                                                 ▼ (BYOK 選択時のみ)
                              OpenAI・Anthropic API (任意, reqwest)
```

- UI（`frontend`）は Tauri の `invoke`（要求）/ `event`（進捗）でコアと通信。HTTP サーバーは存在しない。
- ML（`crates/mojiroku-core`）はアプリプロセス内で実行。STT=ggml/Metal、diarization=ONNX/CoreML、要約=ggml/Metal。
- 外部送信は BYOK 選択時のみ（`reqwest` で OpenAI/Anthropic）。

## 2. 技術スタック一覧

| 層 | 採用 | 備考 |
|---|---|---|
| フロント | Vite, React, TypeScript, Tailwind CSS v4 | Next.js 不採用（[ADR-0006](../decisions/ADR-0006_フロントはViteでNextは不採用.md)）。shadcn/zustand は未導入（素の React state） |
| シェル | Tauri v2（Rust） | ウィンドウ/権限/配布/音声取り込み |
| ML コア | Rust: `whisper-rs`, `sherpa-onnx`(-rs), `llama-cpp-2` | すべて in-process |
| VAD | whisper.cpp 内蔵 Silero VAD（ggml, `WhisperVadContext`） | 無音区間除去。whisper-rs の `state.full()` は内蔵VADをバイパスするため独立適用（[ADR-0008](../decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)） |
| 永続化 | SQLite（`rusqlite` or `sqlx`） | 履歴・設定 |
| BYOK 通信 | `reqwest` | OpenAI/Anthropic |
| キー保管 | `keyring`（OS キーチェーン） | BYOK API キー |
| 型共有 | `ts-rs` 等を検討 | Rust→TS の型生成 |
| モデル | whisper ggml / silero VAD ggml / pyannote seg-3.0 ONNX / 要約 GGUF | バージョンは models で管理 |

> バージョンは次フェーズの scaffold 時に固定し、本表に追記する。

## 3. プロセス構成・ライフサイクル

- **単一プロセス**。重い ML はワーカースレッド / 非同期タスクで実行し、UI スレッドをブロックしない。
- ジョブは**キャンセル可能**。長時間処理（large-v3 の文字起こし等）は中断・再開を考慮。
- 旧案のサイドカー spawn / 監視 / 再起動 / localhost ポート確保は**存在しない**（攻撃面・配管の削減）。

## 4. UI ↔ コア IF（IPC）

Tauri コマンド（`#[tauri::command]`）と `event` で接続する。代表例：

| 種別 | 名前 | 概要 |
|---|---|---|
| command | `start_job(input, options)` | 文字起こし/要約ジョブを起動。`job_id` を返す |
| command | `cancel_job(job_id)` | 実行中ジョブの中断 |
| command | `get_history()` / `get_recording(id)` | 履歴一覧 / 詳細取得 |
| command | `export(recording_id, format)` | md/txt/docx 出力 |
| command | `set_provider(config)` / `set_api_key(provider, key)` | 要約プロバイダ・BYOK 設定 |
| event | `job://progress` | `{job_id, stage, percent}` の進捗ストリーム |
| event | `job://done` / `job://error` | 完了 / エラー通知 |

- リクエスト/レスポンスの型は Rust 側を正とし、`ts-rs` 等で TS 型を生成して齟齬を防ぐ。

## 5. データモデル

履歴・エクスポート・要約出力まで含めたルートエンティティを定義する（話者分離対応を**最初から**内包）。

```
Recording (=Session, ルート)
  ├─ id, source_type(file|mic|live|system), audio_meta(duration, sample_rate, ...), created_at
  ├─ language_switches?  [{ at_ms, language(ja|en) }]   ← schema v13, NULL = no switch
  ├─ Transcript
  │    └─ Segment[]  { start, end, text, speaker_id }   ← 話者分離対応の中核
  ├─ Speaker[]       { id, label, display_name }
  ├─ Summary (=Minutes)  { template_id, content, action_items[] }
  │    └─ ActionItem[]   { text, assignee?, due?, done }
  └─ Job             { id, recording_id, stage, status, progress }

SummaryTemplate      { id, name, prompt, kind(minutes|summary|action_items) }
```

- `Segment.speaker_id` を Phase 1 から持たせることで、Phase 2 の話者分離導入時に**スキーマの retrofit が不要**。
- Phase 1 では `speaker_id` を単一話者/未割当で埋め、Phase 2 で実値を付与する。
- `ActionItem.done` は `action_items.done_at`（スキーマ v12、済みにした日時。NULL = 未済。Issue #337）から読む。詳細ビューに出る版（そのテンプレートの最新版）のやることだけを `set_action_item_done` で済みにする / 戻す。位置のやることの本文が違えば `error.action_item.changed` で何も変えない。済みにしても要約は「古い」にしない。議事録を作り直すと、1 つ前の版で済みだったやることと本文が完全に同じものは同じ `done_at` で済みから始まる。「元に戻す」は前の版をその版の状態のまま戻す。
- `list_open_action_items`（引数なし）は全録音のまだ済みでないやることを 1 回の問い合わせで `OpenActionItem[]`（`recording_id`, `recording_title`, `recording_created_at`, `recording_source_type`, `template_id`, `index`, `text`, `assignee`, `due`）として返す。各テンプレートの最新版だけを数え、「元に戻す」のために残る古い版は数えない。並びは新しい録音が先、1 録音の中は詳細ビューと同じ順（要約、議事録、アクションアイテム、そのほかは最初の版を作った順）。`recording_id`・`template_id`・`index`・`text` をそのまま `set_action_item_done` に渡せる。`done_at` の無い v12 より前の DB をリーダーが開くと全部を未済として返す。`due` はモデルが書いた自由文なので並べ替えにも警告にも使わない（Issue #342）。

## 6. 処理パイプライン

```
音声取り込み → VAD(whisper.cpp 内蔵 Silero/ggml) → STT(whisper-rs) → [Phase2] diarization(sherpa-onnx)
            → 話者マージ(セグメント↔話者ターンの整合) → 要約(llama-cpp-2 or BYOK)
```

- ジョブキューで逐次/並行を制御し、各段で `job://progress` を発行。
- **言語の切り替え**（ADR-0061）: 録音に `recordings.language_switches`（スキーマ v13、system 音声の先頭からの ms、system 音声が無い録音ではマイク音声の先頭から、最初の要素は 0、`ja`/`en`、最大 500 件、切り替えが無ければ NULL。1 件だけの場合は、会議の言語が開始時か停止時の設定と違う）があると、文字起こしジョブは設定の言語ではなくこれに従う。切り替えの前 10 秒（前の切り替えより前は見ない）で、0.4 秒を超える最後の無音を VAD の発話区間から探し、その範囲に入る部分の真ん中で切る。切った窓ごとに言語を固定して文字起こしし、時刻を全体の時刻へ戻す。無音の中の切り替えはその時刻で、範囲に無音が無いか VAD が無い・失敗したときも切り替えの時刻で切る。空の窓は捨て、同じ言語の隣の窓はつなぐ。`Transcript.language` は最も長く覆う言語。会議のマイクトラックは時刻から `mic_offset_ms` を引く（0 未満にしない）。
- **会議中の言語の切り替え**（Issue #365）: `set_meeting_language(language)` は進行中の会議の言語を今から `ja`/`en` に変える（設定は変えない。会議が無ければ `error.meeting.not_running`、それ以外の言語はエラー）。`meeting_language()` は進行中の会議の言語か `None`。会議は開始時の設定の言語で始まり、ライブ字幕は窓ごとに今の言語を読む。同じ言語は何も足さず、5 秒以内に前の言語へ戻すと直前の切り替えを消す。設定の保存で実効の文字起こし言語が変わると切り替えとして数える。停止時に各切り替えの時刻を system 音声（無ければマイク）の最初のサンプルからの ms にして（会議がずっと開始時の言語で、停止時の設定も同じなら空）、ジョブを積む前に `language_switches` へ保存する（「音声だけ保存」でも。保存に失敗しても録音は残る）。
- **モデル load/unload ライフサイクル**: STT 実行 → モデル解放 → 要約モデルをロード、と順に常駐を切り替え、8GB Mac でも同時常駐メモリを抑える（§10）。
- **話者マージ**（受容したトレードオフ）: whisper のセグメント/word タイムスタンプと sherpa の話者ターンを時間軸で突き合わせる。境界ズレの扱いを実装で詰める（[ADR-0005](../decisions/ADR-0005_STTエンジンにwhisper-cppを採用.md)）。

## 7. 音声取り込み設計

- **ファイル**（Phase 1）: Tauri のファイルダイアログ→デコード（ffmpeg 同梱 or symphonia）。
- **マイク**（Phase 3）: OS マイク権限、録音 UI、PCM 取得。
- **ライブ取り込み**（Phase 4）: OS 別のシステム音声キャプチャ。macOS は ScreenCaptureKit / Core Audio（仮想オーディオデバイス不要の方向を優先）、Windows は WASAPI ループバック。**各 OS で単独の設計課題**として扱う。
- **マイクなしの会議録音**（Issue #347）: `start_meeting_recording` に `withoutMic: true` を渡すと、Mac の音声とライブ字幕だけを始め、マイクは開かない（講義やウェビナーで自分の声が文字起こしに入らない）。停止時は始めたときのこの指定で `source_type` を `system`（`SourceType::System`）にする。マイクが無音だった普通の会議は `live` のまま。既定タイトルは `Mac の音声` / `Mac audio`。文字起こしと話者の再分離は相手だけの会議と同じく `-system.wav` で行う。`source_type` は自由文の列なのでスキーマは変えず、古いリーダーは `system` をファイルとして扱う。

## 8. 要約プロバイダ抽象化

- 既定 = 同梱 `llama-cpp-2`（GGUF, in-process, 完全ローカル）。
- 共通トレイト `SummarizeProvider` で実装を切替: `Local(llama)`, `OpenAI(BYOK)`, `Anthropic(BYOK)`, `Ollama(検出時のみ)`。
- BYOK キーは **OS キーチェーン（keyring）** に保管（平文設定ファイルに置かない）。
- 📌 **宿題: 既定モデル選定**。小型ローカル GGUF の**日本語議事録品質**を実機検証して決定する。size ↔ quality ↔「ただ動く（DL サイズ/速度）」の三すくみ。これがプロダクト体験の下限を決める。

## 9. 話者分離設計（Phase 2）

- sherpa-onnx を使用し、**pyannote segmentation-3.0 の ONNX 重みのみ**を採用する（**full pyannote.audio パイプラインではない**）。これに話者埋め込みモデル＋クラスタリングを onnxruntime だけで組み合わせ、オフライン・torch なしで話者分離する。
- 📌 **宿題（B/C 分岐の真の肝）: 会議は話者数が未知**。sherpa-onnx のオフライン diarization は「話者数既知」または「クラスタリングしきい値」を要求する → **しきい値ベースのクラスタリングが必須**で、**このしきい値が日本語会議での実用可否を決める**（生 DER の数字より重要）。実機チューニング項目として明記。
- **案C フォールバックの切替点**: 日本語品質がしきい値調整でも不足する場合、torch pyannote(full pyannote.audio) を**薄い Python サイドカーで Phase 2 のみ遅延起動**する。whisper/llama は Rust ネイティブのまま、Phase 1 は Python ゼロを維持。切替は diarization トレイトの実装差し替えで吸収する（[ADR-0004](../decisions/ADR-0004_話者分離はsherpa-onnxで実現.md)）。

### 9.1 発言単位の話者訂正（Issue #19 増分1）

話者を変える手段は 2 つあり、**粒度が違う**。

| 操作 | 対象 | コマンド |
|---|---|---|
| 改名 | **クラスタ全体**（S1 の表示名を「田中」に） | `rename_speaker` |
| **訂正** | **発言 1 件**（この発言だけ S2 → S1） | `set_segment_speaker` |
| **別の人にする** | **発言 1 件**を新しい話者へ（S2 → 新規 S3。話者行の作成・移動・要約 stale を 1 トランザクション。ラベルは今いる人数の次の番号（id と同じ番号。声紋・紐づけに残る id や既にあるラベルの番号は飛ばす）で、自分の行（self）か「相手N」のラベルがある録音では「相手N」、それ以外は「話者N」。言語は既存ラベルに合わせ、無ければ自分の行のラベル（あなた/You。番号には数えない）に合わせる。会議の自分の発言は動かさない（`error.segment.self_speaker`）。その話者の発言が 1 行だけなら出さない） | `set_segment_new_speaker` |

訂正は `segments.speaker_id` を 1 行だけ更新する。対象は `(recording_id, idx)` で指す。
`idx` は `insert_segments` が `enumerate()` で採番した連番で、`Segment.idx` として API 境界に出る。

**戻り値は `SegmentSpeakerChange { changed, removed_speaker_id }`**（`Result<SegmentSpeakerChange>` → コマンド → `invoke<{ changed; removed_speaker_id }>`）。
`changed` は「実際に変えたか」で、同じ話者を選び直したときは `false` を返して何もしない。`removed_speaker_id` は下の例外で消した話者の id。UI はこれを見て「要約が古い」の表示を
出し分ける — 真偽を知っているのはコアだけなので、**UI 側で現在値と比較させない**
（UI の値が DB と一致している前提に依存してしまう）。

制約:

- **当該録音の `speakers` に無い id は拒否する。** 許すと `speakers` の id 集合と
  `segments.speaker_id` の集合がズレ、改名 UI に出ない話者が発言側だけに生まれる。
- **移動元の話者行は、ふつうは消さない。** 最後の 1 発言を移して発言ゼロになっても、
  `speakers` 行・声紋・ライブラリ紐づけを残す（訂正を戻せるようにするため）。
  例外は「別の人にする」で作った話者（スキーマ v9 の `speakers.manual = 1`）で、表示名・声紋・
  ライブラリ紐づけのどれも無いまま発言ゼロになったら同じトランザクションで消し、`removed_speaker_id` で UI にチップを外させる（Issue #260）。
  書き出しヘッダーの話者一覧は `speakingSpeakerNames`（`frontend/src/lib/types.ts`）で
  実際に発言している人だけに絞る。**訂正モーダルと SpeakerPanel は絞らない**
  （発言ゼロになった話者を選び直せないと訂正が戻せない）。
- **実際に変えたときだけ要約を stale にする。** 要約本文に話者名が出るため。
  同値なら立てない — ローカル要約の作り直しは分単位かかるので、内容が
  変わっていないのに促すのは害。
- `rec_fts` は触らない。body は `segment.text` のみで話者を含まない。
- **文字起こし・話者分離のジョブが待ちか実行中の録音では拒否する**（`error.segment.busy`）。ジョブは
  開始時に発言を読んで終わりに書き戻すので、その間の訂正は失われる。
- **エラーは `error.` 始まりのキーで返し、コマンド層の `core_err` が `CoreError` の
  Display 接頭辞を外す。** キーをコア側の文字列に詰めただけでは `db error: ` が前置され、
  フロントの `translateError`（最初の `": "` でキーを切り出す）に掛からず、
  日本語 UI に英語がそのまま出る。

#### 訂正の記録（スキーマ v11 `speaker_corrections`、Issue #332）

手で話者を変えた発言を `(recording_id, idx)` ごとに 1 行記録する（`store/correction.rs`）。
`predicted` は最初の訂正の前の話者、`corrected` はユーザーが選んだ話者で、NULL は「話者なし」。

- `set_segment_speaker` と `set_segment_new_speaker` が、発言を変えるのと同じトランザクションで書く。
- 同じ発言を再び訂正すると `corrected` だけが変わり、`predicted` は残る。`predicted` に戻すと行を消す。
  今と同じ話者を選んだときは何も変えない。
- `replace_transcript` は、同じトランザクションでその録音の行を消す（`idx` が別の本文を指すため）。
  録音の削除では FK CASCADE で消える。
- 読み出しは `SqliteStore::speaker_corrections(recording_id)`（`idx` 順）。v11 より前の訂正は記録されていない。

#### 再話者分離しても訂正は残る（ADR-0060）

「話者分離をやり直す」は `replace_speaker_assignments` で全発言の話者を入れ替える（ADR-0024）。
訂正した発言は、同じトランザクションの `store::correction::carry` が、選んだ人の新しい id へ戻す。

- 同じ人かどうかは、`self`、表示名、訂正していない発言の多数、声紋の順で決める。
- 見つからない人は、手で作った話者（`speakers.manual = 1`）として、同じ表示名で残す。
- 「話者なし」にした発言は、話者なしのまま残す。
- 記録の行は新しい id に書き換え、`predicted` は新しい分離の結果にする。
  `self` へ、または `self` から移した発言だけは、元の `predicted` の人の新しい id（見つからなければ NULL）にする。

v11 より前の訂正は記録が無いので、再分離すると消える。

## 10. モデル管理

- 初回 DL・キャッシュ（ユーザーデータディレクトリ）・モデル選択 UI。
- 各 OS 向け ONNX Runtime / ggml バイナリの同梱方針。
- **メモリ予算**: モデルごとのフットプリントを把握し load/unload を制御。
- **総フットプリントと初回 DL 体験**を数値で規定（whisper ≈1〜3GB / 要約 GGUF 数GB / sherpa ≈数百MB）。同梱 vs 初回 DL の選択は §14 と連動。
- **削除**（Issue #225）: 設定 › AIモデル › 保存容量の「整理する」で、使っていないモデルを消せる。使用中は決して消さない。使用中とは、常に要るもの（会議の文字起こしの turbo・声の区間検出・話者分離の 2 つ）、設定で選んだ文字起こしモデルと待ち・実行中のジョブが投入時に固めたモデル、次の議事録とタイトル生成が使う要約モデル、会議の録音中の翻訳モデル、取得中のもの。判定は `mojiroku_core::models::storage`。消すときは取得途中の `.part` も消す。

## 11. フロントエンド設計

- 画面: ホーム/取り込み → 処理中（進捗）→ 結果（文字起こし＋議事録の二面）→ 履歴 → 設定。
- 状態管理は当面素の React state（zustand は未導入。必要になれば追加）。Tauri `invoke`/`event` クライアントを `lib/` に集約。
- 型は Rust から生成（§4）。

## 12. 永続化

- SQLite（`rusqlite` 想定）。`Recording` をルートに履歴・`Summary`・`Segment` を保存。
- 保存先は OS のアプリデータディレクトリ。音声原本の保持/破棄はプライバシー設定で選択可能に。

## 13. セキュリティ・権限

- Tauri v2 capabilities で最小権限を宣言（ファイル/録音/画面収録）。
- BYOK キーは keyring。**localhost HTTP を持たないため、旧案のサイドカー認証（localhost 攻撃面）が不要**＝攻撃面が縮小。

## 14. ビルド・配布

- 単一 Tauri バンドル（各 OS）＋モデルファイル。署名/公証（macOS notarization 等）。
- **PyInstaller / torch なしで「凍結地獄」が消える**（[ADR-0003](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md)）。
- 残課題: モデルを**同梱 vs 初回 DL** のどちらにするか、各 OS の ONNX/ggml バイナリ同梱。

## 15. エラーハンドリング・ロギング

- ジョブ失敗（モデル未 DL / メモリ不足 / 音声デコード失敗 / BYOK 認証失敗）をユーザーに分かる形で提示。
- ローカルログ（回転）。クラッシュ時の安全な復帰（履歴は破損させない）。

## 16. テスト戦略

- frontend: Vitest（純ロジック・ストア）。
- `mojiroku-core`: `cargo test`。短いモック音声で STT/話者マージ/パイプラインを単体テスト。
- `src-tauri`: コマンドの結合テスト。
- diarization しきい値・既定 GGUF 品質は、テストとは別に**実機評価スパイク**で測る。
