# Architecture decision records

Keep final decisions here, including options we rejected. Explain the context,
alternatives, reasoning and consequences. Include detailed comparisons and
test results in the relevant record, as in [ADR-0009](ADR-0009_話者分離スパイク結果.md).
For release and in-app update procedures, see [release operations](../operations/release-and-update.md).

## Naming

Use `ADR-NNNN_title.md` with a four-digit number. Append one entry to the list
in numerical order using `- [ADR-NNNN](filename) Title — key point`.

## Records

- [ADR-0001](ADR-0001_アーキテクチャ決定記録を残す.md) Keep architecture decision records (ADRs)
- [ADR-0002](ADR-0002_デスクトップ基盤にTauri-v2を採用.md) Use Tauri v2 for the desktop app
- [ADR-0003](ADR-0003_MLをRust単一ランタイムに集約.md) Consolidate ML in Rust and remove the Python sidecar (revised by ADR-0007)
- [ADR-0004](ADR-0004_話者分離はsherpa-onnxで実現.md) Use sherpa-onnx with pyannote segmentation-3.0 ONNX weights for diarization (see ADR-0009 and ADR-0028)
- [ADR-0005](ADR-0005_STTエンジンにwhisper-cppを採用.md) Use whisper.cpp through whisper-rs for speech recognition
- [ADR-0006](ADR-0006_フロントはViteでNextは不採用.md) Choose Vite and React over Next.js
- [ADR-0007](ADR-0007_要約llamaを別バイナリsidecarに分離.md) Isolate local llama.cpp summaries in a sidecar to avoid ggml collisions
- [ADR-0008](ADR-0008_VADはwhisper内蔵Sileroを独立適用.md) Run whisper.cpp's Silero VAD separately because state.full() bypasses it
- [ADR-0009](ADR-0009_話者分離スパイク結果.md) Diarization spike supports sherpa-onnx with consolidation in Phase 2b (segmentation replaced in ADR-0028)
- [ADR-0010](ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md) Expose local meeting history through a separate read-only stdio MCP server
- [ADR-0011](ADR-0011_配布は未署名dmgでCloudflareとReleases.md) Distribute an unsigned DMG through a Cloudflare site and public GitHub Releases (signing changed in ADR-0022 and licensing in ADR-0027)
- [ADR-0012](ADR-0012_設定永続化とBYOKキーチェーンと要約分岐.md) Persist settings, store BYOK secrets in Keychain and route summary requests
- [ADR-0013](ADR-0013_Notion書き出し.md) Export minutes to a Notion child page using a core exporter and internal token (OAuth added in ADR-0019)
- [ADR-0014](ADR-0014_Slack送信.md) Send summaries to Slack through an incoming webhook and a core exporter (OAuth added in ADR-0019)
- [ADR-0015](ADR-0015_PDF書き出し.md) Export PDF with top-level window.print, a Tauri permission and print styles
- [ADR-0016](ADR-0016_カレンダー取り込み.md) Import calendar events from a private read-only iCal URL (Google OAuth added in ADR-0019)
- [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md) Capture system audio in meeting mode with ScreenCaptureKit
- [ADR-0018](ADR-0018_話者ライブラリの声紋照合.md) Match speakers across meetings with local voice embeddings — TitaNet matching still needs threshold calibration
- [ADR-0019](ADR-0019_連携のOAuthワンクリック化.md) Connect Slack, Google and Notion via OAuth with loopback and a free Worker
- [ADR-0020](ADR-0020_自動リリースパイプライン.md) Automate releases with GitHub Actions and a dynamic Worker manifest
- [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md) Catch native exceptions at the FFI boundary and serialize heavy ML jobs
- [ADR-0022](ADR-0022_AppleDeveloperID署名とnotarization.md) Sign releases with Apple Developer ID and notarize them
- [ADR-0023](ADR-0023_録音PCMのspool化.md) Spool PCM to disk while recording — about 13 MB per track
- [ADR-0024](ADR-0024_バックグラウンドジョブ基盤.md) Separate capture from heavy processing with a persistent job queue — schema v5 requires rebuilding MCP (amended by ADR-0060 and ADR-0062)
- [ADR-0025](ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開.md) Expose remote MCP through an OAuth 2.1 gateway and Cloudflare Tunnel
- [ADR-0026](ADR-0026_会議開始の自動録音プロンプト.md) Prompt users to record when a calendar meeting starts — users confirm before recording
- [ADR-0027](ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) Open the source under AGPL-3.0-or-later with a contributor agreement — v0.5.1 and earlier keep the previous EULA
- [ADR-0028](ADR-0028_話者分離segmentationをpyannoteに差し替え.md) Replace Reverb v1 with pyannote-segmentation-3.0 for diarization — fewer wrong speakers at the cost of more unassigned frames (for more than eight people since ADR-0070)
- [ADR-0029](ADR-0029_プロンプトはモデル自身のchatテンプレートで組む.md) Build prompts from each model's own chat template
- [ADR-0030](ADR-0030_要約モデルを端末のメモリで段分けする.md) Choose a local summary model by installed memory — use 9B from 16 GB and keep cached models (small tier updated in ADR-0044)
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
- [ADR-0062](ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md) Translate a saved transcript in the background and keep one translation per line — amends ADR-0024 and ADR-0046 (amended by ADR-0071); the model of live translation, a job that gives way to all others and keeps its finished lines when stopped, translations matched by the exact text
- [ADR-0063](ADR-0063_Take_the_chapters_of_a_recording_from_its_minutes.md) Take the chapters of a recording from its minutes — the topics under Flow with their times; no separate model run, nothing new stored
- [ADR-0064](ADR-0064_Answer_questions_about_a_meeting_from_the_whole_transcript_and_show_the_real_lines.md) Answer questions about a meeting from the whole transcript and show the real lines — no embeddings in the first step; the app looks up every cited time and warns when there is none
- [ADR-0065](ADR-0065_Dictate_into_other_apps_without_a_language_model.md) Dictate into other apps without a language model — hold a shortcut, off by default, nothing saved; punctuation from Whisper, fillers and settled corrections taken out by rule
- [ADR-0066](ADR-0066_Offer_Cohere_Transcribe_as_a_trial_choice_in_its_own_process.md) Offer Cohere Transcribe as a trial choice in its own process — transcribe.cpp in the `mojiroku-stt` sidecar, windows up to 28 s, one line per sentence; Whisper turbo stays the default and does live transcription
- [ADR-0067](ADR-0067_Offer_Nemotron_as_a_trial_choice_to_tell_speakers_apart.md) Offer Nemotron as a trial choice to tell speakers apart — runs in `mojiroku-stt`, up to eight speakers; TitaNet still makes the voiceprints (the default since ADR-0070)
- [ADR-0068](ADR-0068_Transcribe_a_part_again_that_lost_a_sentence.md) Transcribe a part again that lost a sentence — much speech and little text for the pace of the recording; files and finished recordings only, the new text counts only if it adds at least half of the missing letters
- [ADR-0069](ADR-0069_Ask_Whisper_for_punctuation_in_Japanese_recordings_and_keep_it_from_skipping_speech.md) Ask Whisper for punctuation in Japanese recordings and keep it from skipping speech — a punctuated sentence before every audio window of a file or finished recording; vendored whisper.cpp goes on after an early end and may not jump more than 2 seconds ahead
- [ADR-0070](ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md) Tell speakers apart with Nemotron by default — up to eight people; pyannote with clustering stays for larger meetings and steps in when Nemotron cannot be downloaded
- [ADR-0071](ADR-0071_Translate_a_transcript_line_with_the_lines_said_just_before_it.md) Translate a transcript line with the lines said just before it — amends ADR-0062; up to three lines, none for a text that comes twice
