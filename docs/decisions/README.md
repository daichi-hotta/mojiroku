# 意思決定

このディレクトリは、ADR と採用判断、不採用判断を記録するための場所です。

検証や設計の結果として最終判断が確定したものを配置し、背景と理由を後から追えるようにします。

## 配置方針

- 最終的な採用判断、不採用判断を置く
- 背景、比較案、判断理由、影響が追える形で残す
- 詳細な比較・検証の結果は該当 ADR（例: [`ADR-0009_話者分離スパイク結果.md`](ADR-0009_話者分離スパイク結果.md)）に併記する
- リリースとアプリ内アップデートの運用手順は [`operations/release-and-update.md`](../operations/release-and-update.md)

## 命名の目安

- `ADR-NNNN_タイトル.md`（番号は 4 桁。既存 ID 表記に揃える）
- 追加したら下の一覧の末尾に番号順で 1 行足す（`- [ADR-NNNN](ファイル) タイトル — 要点`）

## 現在の ADR

- [ADR-0001](ADR-0001_アーキテクチャ決定記録を残す.md) アーキテクチャ決定記録（ADR）を残す — 重要な技術判断を ADR として時系列で記録する方針
- [ADR-0002](ADR-0002_デスクトップ基盤にTauri-v2を採用.md) デスクトップアプリ基盤に Tauri v2 を採用 — ローカル ML・$0 維持費・ネイティブ高速化のため Tauri v2
- [ADR-0003](ADR-0003_MLをRust単一ランタイムに集約.md) ML を Rust 単一ランタイムに集約（Python サイドカーを廃止） — PyInstaller/torch を避け全 ML を Rust in-process で実装（案B）
- [ADR-0004](ADR-0004_話者分離はsherpa-onnxで実現.md) 話者分離は sherpa-onnx（pyannote seg-3.0 の ONNX 重みのみ）で実現 — pyannote seg-3.0 ONNX 重み + sherpa-onnx で torch なし話者分離
- [ADR-0005](ADR-0005_STTエンジンにwhisper-cppを採用.md) STT エンジンに whisper.cpp（whisper-rs）を採用 — faster-whisper が Metal 非対応のため STT は whisper.cpp
- [ADR-0006](ADR-0006_フロントはViteでNextは不採用.md) フロントは Vite + React（Next.js を使わない） — Tauri 静的出力向けに Next.js を外し Vite + React
- [ADR-0007](ADR-0007_要約llamaを別バイナリsidecarに分離.md) ローカル要約 llama.cpp を別バイナリ sidecar に分離（whisper との ggml 衝突） — whisper.cpp と llama.cpp の ggml 衝突回避で要約を別バイナリ化
- [ADR-0008](ADR-0008_VADはwhisper内蔵Sileroを独立適用.md) VAD は whisper.cpp 内蔵 Silero を独立適用（whisper-rs の `state.full()` は内蔵VADをバイパス） — `state.full()` が内蔵 VAD をバイパスするため独立適用
- [ADR-0009](ADR-0009_話者分離スパイク結果.md) 話者分離スパイク結果 — sherpa-onnx で go（Phase 2b で consolidation 前提） — 日本語会議で分離可能・consolidation で purity 改善 → sherpa-onnx で go（PoC）
- [ADR-0010](ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md) ローカル MCP サーバーを stdio 別バイナリで提供（履歴 DB を読み取り専用公開） — 履歴 DB を読み取り専用・stdio 別バイナリで Claude から検索参照
- [ADR-0011](ADR-0011_配布は未署名dmgでCloudflareとReleases.md) 配布: 未署名 .dmg + Cloudflare ランディング + 公開 Releases repo — 未署名 .dmg + Cloudflare + GitHub Releases で $0 配布
- [ADR-0012](ADR-0012_設定永続化とBYOKキーチェーンと要約分岐.md) 設定の永続化 + BYOK シークレットのキーチェーン保管 + 要約のローカル/クラウド分岐 — settings.json + OS キーチェーン + 要約のローカル/クラウド分岐
- [ADR-0013](ADR-0013_Notion書き出し.md) Notion 書き出し（内部インテグレーション トークン = BYOK・ページ親・コア exporter） — 内部トークン BYOK + page 親で議事録作成（認証は 0019 で OAuth 化）
- [ADR-0014](ADR-0014_Slack送信.md) Slack 送信（Incoming Webhook = BYOK・要約のみ・コア exporter） — Incoming Webhook で要約のみ投稿・mrkdwn 変換（認証は 0019 で OAuth 化）
- [ADR-0015](ADR-0015_PDF書き出し.md) PDF 書き出し（ブラウザ印刷 = トップレベル window.print ＋ capability ＋ content-only CSS） — window.print + capability + @media print で選択可テキスト PDF
- [ADR-0016](ADR-0016_カレンダー取り込み.md) カレンダー取り込み（限定公開 iCal URL = 秘密 URL を貼るだけ・読み取り専用） — 限定公開 iCal URL で次の予定取り込み（取得は 0019 で Google OAuth へ）
- [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md) 会議モード: システム音声キャプチャ方式（ScreenCaptureKit 先行スパイク） — ScreenCaptureKit でシステム音声キャプチャ（実機 26.5 で go）
- [ADR-0018](ADR-0018_話者ライブラリの声紋照合.md) 話者ライブラリ: 端末内声紋でのクロス会議照合（埋め込みスパイク） — TitaNet 埋め込みでクロス会議照合（方向性 go・τ は実運用較正）
- [ADR-0019](ADR-0019_連携のOAuthワンクリック化.md) 連携の OAuth ワンクリック化（Slack / Google / Notion・loopback + Worker ブローカー・$0 維持） — loopback PKCE + Worker ブローカーで連携をワンクリック化
- [ADR-0020](ADR-0020_自動リリースパイプライン.md) 自動リリースパイプライン（GitHub Actions・Worker プロキシでマニフェスト動的化・$0 維持） — `version` バンプ→CI が .app/.dmg をビルド→署名検証→公開 Releases へ自動リリース
- [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md) FFI 例外シールドと重い ML ジョブの直列化（クラッシュ/フリーズ対策） — C++ 例外を境界で Err 化（クラッシュ根絶）＋重い ML ジョブを 1 本に直列化（メモリ枯渇予防）
- [ADR-0022](ADR-0022_AppleDeveloperID署名とnotarization.md) 配布に Apple Developer ID 署名 + notarization を導入 — 配布に Developer ID 署名+notarization（CI env 駆動・quarantine 付きでも警告なし起動）
- [ADR-0023](ADR-0023_録音PCMのspool化.md) 録音 PCM の spool 化（キャプチャ中のディスク逐次書き出し） — キャプチャ中に WAV へ逐次書き出し（長時間会議のメモリを ~13MB/トラックで一定に）
- [ADR-0024](ADR-0024_バックグラウンドジョブ基盤.md) バックグラウンドジョブ基盤（永続キューでキャプチャと重い処理を分離） — 永続ジョブキュー（v5）でキャプチャと重い処理を分離（後付け話者分離/録音のみ→後処理/並行録音・MCP は v5 core から再ビルド） (amended by ADR-0060 and ADR-0062)
- [ADR-0025](ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開.md) リモート MCP を OAuth 2.1 ゲートウェイ + Cloudflare Tunnel で公開 — claude.ai から議事録を引けるよう mojiroku-mcp に HTTP モードを足し、OAuth ゲートウェイ（Cloudflare Worker）+ Tunnel で $0 公開（読み取り専用・単一ユーザーのパスフレーズ同意）
- [ADR-0026](ADR-0026_会議開始の自動録音プロンプト.md) 会議開始の自動録音プロンプト（カレンダー時刻トリガー＋メニューバー常駐＋通知→アプリ内確認） — 会議開始時に録音を促す。増分1=カレンダー開始時刻トリガー＋メニューバー常駐＋通知→アプリ内確認（macOS はアクションボタン非対応）。検知は増分2。prompt-only（自動録音しない）
- [ADR-0027](ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) ライセンスを AGPL-3.0 + CLA に決定（オープンソース化） — オープンソース化。AGPL-3.0-or-later + 許諾型 CLA（ADR-0011 の独自 EULA を supersede）。v0.6.0 以降が AGPL・v0.5.1 以前は旧 EULA。source-available はデスクトップで空文化するため不採用
- [ADR-0028](ADR-0028_話者分離segmentationをpyannoteに差し替え.md) 話者分離 segmentation を pyannote-segmentation-3.0 に差し替え（reverb-v1 のライセンス撤回） — segmentation の reverb-diarization-v1 が Rev Model Non-Production License（Outputs にも及ぶ）と判明 → pyannote-segmentation-3.0（MIT, CNRS）に差し替え。ADR-0009 の「被覆」指標は過剰検出を報奨していた（recall −3.4pt / precision +29pt）。出荷ゲートの purity 再スパイクは 2026-08-21 に実施し PASS（誤帰属は reverb の半分以下・製品粒度では同等以上。ただしフレーム単位では reverb が 5pt 上）。再現資材は `eval/diarization/`
- [ADR-0029](ADR-0029_プロンプトはモデル自身のchatテンプレートで組む.md) プロンプトはモデル自身の chat テンプレートで組む — 要約 sidecar が Qwen2.5 の ChatML を直書きしていたのをやめ、GGUF に焼かれた chat テンプレートを使う。非 Qwen 系は `<|im_end|>` を特殊トークンとして持たないため文字列として出力し生成が止まらなかった（実測: 非 Qwen 5 本すべてで漏れ / Qwen 6 本は 0 件）。**Qwen2.5 では旧実装と出力が完全一致**（GGUF のテンプレートが手書き ChatML と同一）。BOS はテンプレート次第なので決め打ちしない
- [ADR-0030](ADR-0030_要約モデルを端末のメモリで段分けする.md) 要約モデルを端末のメモリで段分けする — 要約モデルを搭載メモリで段分けする。1 行 1 モデルのカタログ（DL 元・ハッシュ・サイズ・段・採用可否）に集約。**2026-08-30 に中・大の段を Qwen3.5-9B へ差し替えた**（決め手は機械採点ではなく議事録の中身——現行は 27,947 字の会議でも 410 字しか出さない。ピーク RSS は +0.27GB のみ）。小の段は軽い候補が実会議のゲートで 2 件落ちたため現行を据え置き。見るのは搭載メモリ（空きは起動ごとに変わり判定が安定しない）、分からなければ小さい方へ倒す（重すぎ＝クラッシュしうる / 軽すぎ＝質が落ちるだけ）。手元にあるモデルは黙って置き換えない（キャッシュ優先をテストで固定）。境界の値と品質ゲートは未測定
- [ADR-0031](ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md) Separate VAD speech spans with silence before whisper; return an empty transcript when the VAD finds no speech — Issue #65, missing-text half. The Silero thresholds were not the cause: on a 257 s two-track meeting the VAD kept the quiet backchannels, but gluing the spans back to back made whisper merge utterances and drop short replies. Padded spans are now separated by 1 s of silence (segments 26→39 mic, 28→71 system, same content, ~20% more STT wall time), the time map snaps gap times to the neighbouring span, and a VAD result with no speech returns an empty transcript instead of feeding raw silence to whisper (60 s of silence used to come back as two hallucinated segments). Thresholds unchanged; chunked whisper calls and `no_context` rejected
- [ADR-0032](ADR-0032_Disable_rolling_Whisper_text_history.md) Disable rolling Whisper text history — prevent decoded text from reinforcing repetition across audio windows (amended by ADR-0059).
- [ADR-0033](ADR-0033_Evaluate_beam_search_before_changing_the_default.md) Evaluate beam search before changing the default — Keep greedy as the file and live default after the public FLEURS sample shows no aggregate accuracy gain from beam 5. Add an explicit offline decoder option and a reproducible CER/WER harness.
- [ADR-0034](ADR-0034_Offer_full_Whisper_large_v3_for_offline_transcription.md) Offer full Whisper large-v3 for offline transcription — Offer full large-v3 q5_0 as an explicit offline choice; keep turbo for defaults and live transcription. Snapshot model selection in queued jobs and compare both models with the public FLEURS harness.
- [ADR-0035](ADR-0035_Bounded_level_adjustment_for_quiet_VAD_input.md) Adjust very quiet audio for VAD analysis without changing Whisper's input — preserve quiet speech without changing Whisper audio or restoring the silence fallback.
- [ADR-0036](ADR-0036_Opt_in_language_switching_at_speech_pauses.md) Opt into language re-detection at speech pauses — re-detect language between speech windows while keeping Auto unchanged.
- [ADR-0037](ADR-0037_Optional_local_live_translation.md) Optional local live translation — Opt-in Japanese/English translation with an isolated 9B sidecar, bounded caption work, session cancellation, and shared ML scheduling.
- [ADR-0038](ADR-0038_Background_model_downloads_and_saved_live_translations.md) Background model downloads and saved live translations
- [ADR-0039](ADR-0039_Restrict_automatic_recognition_to_Japanese_and_English.md) Restrict automatic recognition to Japanese and English
- [ADR-0040](ADR-0040_Preserve_brief_speakers_during_cleanup.md) Preserve brief speakers during cleanup
- [ADR-0041](ADR-0041_Control_speaker_fragmentation.md) Control speaker fragmentation during cleanup
- [ADR-0042](ADR-0042_Judge_short_turn_speakers_against_the_anchors_own_short_turns.md) Judge short-turn speakers against the anchor's own short turns
- [ADR-0043](ADR-0043_Block_simplified_Chinese_characters_in_Japanese_output.md) Block simplified Chinese characters in Japanese output
- [ADR-0044](ADR-0044_Qwen3.5-4B_for_the_small_summary_tier.md) Qwen3.5-4B for the small summary tier
- [ADR-0045](ADR-0045_Follow_the_macOS_appearance_with_one_token_set.md) Follow the macOS appearance with one token set
- [ADR-0046](ADR-0046_Cancel_running_jobs_cooperatively.md) Cancel running jobs cooperatively (amended by ADR-0062: a stopped translation keeps its finished lines)
- [ADR-0047](ADR-0047_Auto-title_recordings_locally_after_transcription.md) Auto-title recordings locally after transcription
- [ADR-0048](ADR-0048_Save_the_live_transcript_next_to_the_final_transcript.md) Save the live transcript next to the final transcript
- [ADR-0049](ADR-0049_Auto-merge_qualifying_agent_PRs_into_develop.md) Auto-merge qualifying agent PRs into develop
- [ADR-0050](ADR-0050_Drop_meeting_mic_segments_that_are_leaked_remote_audio.md) Drop meeting mic segments that are leaked remote audio
- [ADR-0051](ADR-0051_Offer_only_Japanese_or_English_as_the_transcription_language.md) Offer only Japanese or English as the transcription language
- [ADR-0052](ADR-0052_CI_scope_and_recording_checks.md) Scope CI and share the macOS recording bundle
- [ADR-0053](ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md) Connect Claude on the same Mac in one click, and reach claude.ai through a mojiroku relay
- [ADR-0054](ADR-0054_Optional_mojiroku_accounts_with_Apple_and_Google_sign-in.md) Optional mojiroku accounts with Apple and Google sign-in, stored in Cloudflare D1
- [ADR-0055](ADR-0055_Serve_releases_from_R2_through_mojiroku.com_and_count_downloads_and_update_checks.md) Serve releases from R2 through mojiroku.com, and count downloads and update checks
- [ADR-0056](ADR-0056_Keep_what_runs_on_the_users_computer_public_and_mojirokus_servers_and_operations_private.md) Keep what runs on the user's computer public, and mojiroku's servers and operations private
- [ADR-0057](ADR-0057_Use_the_glound_Clear_B_palette_in_the_app_and_on_the_site.md) Use the glound "Clear B" palette in the app and on the site
- [ADR-0058](ADR-0058_Name_speakers_automatically_when_the_voice_clearly_matches_the_speaker_library.md) Name speakers automatically when the voice clearly matches the speaker library — τ 0.75, margin 0.15, one person per voice, undo from the chip, setting default ON
- [ADR-0059](ADR-0059_Give_Whisper_a_list_of_terms_before_every_audio_window.md) Give Whisper a list of terms before every audio window — amends ADR-0032; vendored `carry_initial_prompt` default, at most 223 tokens, no decoded text between windows
- [ADR-0060](ADR-0060_Keep_hand-corrected_speakers_when_speakers_are_detected_again.md) Keep hand-corrected speakers when speakers are detected again — amends ADR-0024; a person who is not found again stays as a speaker made by hand
- [ADR-0061](ADR-0061_Transcribe_each_part_of_a_meeting_in_the_language_chosen_at_that_time.md) Transcribe each part of a meeting in the language chosen at that time — amends ADR-0051; the recording keeps the switches, cuts move back to the last pause, transcribing again follows them
- [ADR-0062](ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md) Translate a saved transcript in the background and keep one translation per line — amends ADR-0024 and ADR-0046; the model of live translation, a job that gives way to all others and keeps its finished lines when stopped, translations matched by the exact text
- [ADR-0063](ADR-0063_Take_the_chapters_of_a_recording_from_its_minutes.md) Take the chapters of a recording from its minutes — the topics under 話の流れ with their times; no separate model run, nothing new stored
- [ADR-0064](ADR-0064_Answer_questions_about_a_meeting_from_the_whole_transcript_and_show_the_real_lines.md) Answer questions about a meeting from the whole transcript and show the real lines — no embeddings in the first step; the app looks up every cited time and warns when there is none
