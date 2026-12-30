# Architecture decision records

Final technical decisions and their rejected alternatives live here. Each record explains context, options, reasoning, and consequences, along with experiment or evaluation results where relevant (see [ADR-0009](ADR-0009_話者分離スパイク結果.md)).
For release and in-app update procedures, see [release operations](../operations/release-and-update.md).

## Naming

Use `ADR-NNNN_<title>.md` with a four-digit sequence number, and append one row in numerical order to the table below. Keep each row concise; leave full measurements inside the ADR file.

## Records

| ADR | Decision | Notes |
|---|---|---|
| [ADR-0001](ADR-0001_アーキテクチャ決定記録を残す.md) | Keep architecture decision records (ADRs) | |
| [ADR-0002](ADR-0002_デスクトップ基盤にTauri-v2を採用.md) | Use Tauri v2 for the desktop app | |
| [ADR-0003](ADR-0003_MLをRust単一ランタイムに集約.md) | Consolidate ML in Rust and drop the Python sidecar | Revised by ADR-0007 |
| [ADR-0004](ADR-0004_話者分離はsherpa-onnxで実現.md) | Use sherpa-onnx with pyannote segmentation-3.0 ONNX weights for diarization | See ADR-0009, ADR-0028 |
| [ADR-0005](ADR-0005_STTエンジンにwhisper-cppを採用.md) | Use whisper.cpp through whisper-rs for speech recognition | |
| [ADR-0006](ADR-0006_フロントはViteでNextは不採用.md) | Choose Vite and React over Next.js | |
| [ADR-0007](ADR-0007_要約llamaを別バイナリsidecarに分離.md) | Isolate local llama.cpp summaries in a sidecar to avoid ggml symbol collisions | |
| [ADR-0008](ADR-0008_VADはwhisper内蔵Sileroを独立適用.md) | Run whisper.cpp's Silero VAD separately because `state.full()` bypasses it | |
| [ADR-0009](ADR-0009_話者分離スパイク結果.md) | Diarization spike supports sherpa-onnx with consolidation | Segmentation replaced in ADR-0028 |
| [ADR-0010](ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md) | Expose local meeting history through a separate read-only stdio MCP server | |
| [ADR-0011](ADR-0011_配布は未署名dmgでCloudflareとReleases.md) | Distribute an unsigned DMG via Cloudflare and public GitHub Releases | Signing changed in ADR-0022; license in ADR-0027 |
| [ADR-0012](ADR-0012_設定永続化とBYOKキーチェーンと要約分岐.md) | Persist settings, store BYOK secrets in Keychain, and route summary requests | |
| [ADR-0013](ADR-0013_Notion書き出し.md) | Export minutes to a Notion child page via core exporter and internal token | OAuth added in ADR-0019 |
| [ADR-0014](ADR-0014_Slack送信.md) | Send summaries to Slack via incoming webhook and core exporter | OAuth added in ADR-0019 |
| [ADR-0015](ADR-0015_PDF書き出し.md) | Export PDF with top-level `window.print`, Tauri permission, and print CSS | |
| [ADR-0016](ADR-0016_カレンダー取り込み.md) | Import calendar events from a private read-only iCal URL | Google OAuth added in ADR-0019 |
| [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md) | Capture system audio in meeting mode with ScreenCaptureKit | |
| [ADR-0018](ADR-0018_話者ライブラリの声紋照合.md) | Match speakers across meetings with local TitaNet voice embeddings | Threshold needs field calibration |
| [ADR-0019](ADR-0019_連携のOAuthワンクリック化.md) | Connect Slack, Google, and Notion via OAuth with loopback and a free Worker | |
| [ADR-0020](ADR-0020_自動リリースパイプライン.md) | Automate releases with GitHub Actions and a dynamic Worker manifest | |
| [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md) | Catch native C++ exceptions at the FFI boundary and serialize heavy ML jobs | Amended by ADR-0073 |
| [ADR-0022](ADR-0022_AppleDeveloperID署名とnotarization.md) | Sign releases with Apple Developer ID and notarize them | |
| [ADR-0023](ADR-0023_録音PCMのspool化.md) | Spool PCM to disk while recording (about 13 MB per track) | |
| [ADR-0024](ADR-0024_バックグラウンドジョブ基盤.md) | Separate capture from heavy processing with a persistent job queue | Schema v5; amended by ADR-0060, ADR-0062, ADR-0073 |
| [ADR-0025](ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開.md) | Expose remote MCP through an OAuth 2.1 gateway and Cloudflare Tunnel | |
| [ADR-0026](ADR-0026_会議開始の自動録音プロンプト.md) | Prompt users to record when a calendar meeting starts | User confirmation required |
| [ADR-0027](ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) | Open the source under AGPL-3.0-or-later with a CLA | v0.5.1 and earlier remain under old EULA |
| [ADR-0028](ADR-0028_話者分離segmentationをpyannoteに差し替え.md) | Replace Reverb v1 with pyannote-segmentation-3.0 for diarization | Fewer wrong speakers, more unassigned frames (for more than eight people since ADR-0070) |
| [ADR-0029](ADR-0029_プロンプトはモデル自身のchatテンプレートで組む.md) | Build prompts from each model's own chat template | |
| [ADR-0030](ADR-0030_要約モデルを端末のメモリで段分けする.md) | Select local summary model by installed RAM (9B at 16 GB+) | Small tier updated in ADR-0044 |
| [ADR-0031](ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md) | Insert 1 s silence between VAD spans and return empty transcript on no speech | Fixes missing short replies and silence hallucinations (#65); since 2026-12-28 a line is cut at a long pause |
| [ADR-0032](ADR-0032_Disable_rolling_Whisper_text_history.md) | Disable rolling Whisper text history across audio windows | Prevents repetition loops; amended by ADR-0059 |
| [ADR-0033](ADR-0033_Evaluate_beam_search_before_changing_the_default.md) | Keep greedy decoding as default and add beam-5 offline evaluation harness (`eval/stt/`) | No UI setting |
| [ADR-0034](ADR-0034_Offer_full_Whisper_large_v3_for_offline_transcription.md) | Offer full Whisper large-v3 q5_0 as an explicit offline option | Turbo stays default and live model |
| [ADR-0035](ADR-0035_Bounded_level_adjustment_for_quiet_VAD_input.md) | Apply bounded gain (up to 16x) to very quiet audio for VAD analysis only | Whisper input stays raw |
| [ADR-0036](ADR-0036_Opt_in_language_switching_at_speech_pauses.md) | Opt-in language re-detection at speech pauses | Mixed mode no longer offered in Settings (ADR-0051); legacy queued jobs still run |
| [ADR-0037](ADR-0037_Optional_local_live_translation.md) | Optional local live ja/en translation with an isolated 9B sidecar | Requires 16 GB+ RAM; updated by ADR-0038, ADR-0073, ADR-0080 |
| [ADR-0038](ADR-0038_Background_model_downloads_and_saved_live_translations.md) | Background model downloads and persisted live translations | Schema v7 |
| [ADR-0039](ADR-0039_Restrict_automatic_recognition_to_Japanese_and_English.md) | Restrict automatic language detection to Japanese and English | |
| [ADR-0040](ADR-0040_Preserve_brief_speakers_during_cleanup.md) | Preserve brief speakers during diarization cleanup | |
| [ADR-0041](ADR-0041_Control_speaker_fragmentation.md) | Control speaker fragmentation during diarization cleanup | |
| [ADR-0042](ADR-0042_Judge_short_turn_speakers_against_the_anchors_own_short_turns.md) | Judge short-turn speakers against the anchor's own short turns | |
| [ADR-0043](ADR-0043_Block_simplified_Chinese_characters_in_Japanese_output.md) | Block simplified Chinese characters in Japanese summary output via logit bias | Amended by ADR-0071 (also translations) |
| [ADR-0044](ADR-0044_Qwen3.5-4B_for_the_small_summary_tier.md) | Use Qwen3.5-4B for the sub-16 GB summary tier | Updates ADR-0030 |
| [ADR-0045](ADR-0045_Follow_the_macOS_appearance_with_one_token_set.md) | Follow macOS light/dark appearance with one CSS token set | |
| [ADR-0046](ADR-0046_Cancel_running_jobs_cooperatively.md) | Cancel running jobs cooperatively via per-job flag | Amended by ADR-0062 |
| [ADR-0047](ADR-0047_Auto-title_recordings_locally_after_transcription.md) | Auto-title recordings locally after transcription when a local model is cached | |
| [ADR-0048](ADR-0048_Save_the_live_transcript_next_to_the_final_transcript.md) | Save live transcript alongside the final transcript | Schema v8; amended by ADR-0073, ADR-0077 |
| [ADR-0049](ADR-0049_Auto-merge_qualifying_agent_PRs_into_develop.md) | Auto-merge qualifying agent PRs into `develop` | Amended on 2026-12-24: open P2 findings do not stop a merge |
| [ADR-0050](ADR-0050_Drop_meeting_mic_segments_that_are_leaked_remote_audio.md) | Drop meeting mic segments caused by leaked remote audio | Amended by ADR-0073, ADR-0077 |
| [ADR-0051](ADR-0051_Offer_only_Japanese_or_English_as_the_transcription_language.md) | Offer only Japanese or English as the transcription language | Amended by ADR-0061 |
| [ADR-0052](ADR-0052_CI_scope_and_recording_checks.md) | Scope CI checks and share the macOS recording bundle across jobs | |
| [ADR-0053](ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md) | One-click local Claude MCP setup and a mojiroku relay for claude.ai | |
| [ADR-0054](ADR-0054_Optional_mojiroku_accounts_with_Apple_and_Google_sign-in.md) | Optional mojiroku accounts with Apple and Google sign-in on Cloudflare D1 | |
| [ADR-0055](ADR-0055_Serve_releases_from_R2_through_mojiroku.com_and_count_downloads_and_update_checks.md) | Serve releases from R2 via `mojiroku.com` and count downloads and update checks | |
| [ADR-0056](ADR-0056_Keep_what_runs_on_the_users_computer_public_and_mojirokus_servers_and_operations_private.md) | Keep client code public and mojiroku's servers and operations private | |
| [ADR-0057](ADR-0057_Use_the_glound_Clear_B_palette_in_the_app_and_on_the_site.md) | Use the glound "Clear B" palette in the app and website | |
| [ADR-0058](ADR-0058_Name_speakers_automatically_when_the_voice_clearly_matches_the_speaker_library.md) | Auto-name speakers on high-confidence speaker-library matches | `τ = 0.75`, margin `0.15`, default on, undoable |
| [ADR-0059](ADR-0059_Give_Whisper_a_list_of_terms_before_every_audio_window.md) | Pass user terms to Whisper before every audio window via `carry_initial_prompt` | Amends ADR-0032; max 223 tokens, no decoded carryover |
| [ADR-0060](ADR-0060_Keep_hand-corrected_speakers_when_speakers_are_detected_again.md) | Preserve hand-corrected speakers across re-diarization | Amends ADR-0024; amended by ADR-0085 |
| [ADR-0061](ADR-0061_Transcribe_each_part_of_a_meeting_in_the_language_chosen_at_that_time.md) | Transcribe each meeting segment in the language selected at that time | Amends ADR-0051; updated by ADR-0073; schema v13 |
| [ADR-0062](ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md) | Translate saved transcripts in the background, one translation per line | Amends ADR-0024, ADR-0046; keeps completed lines on stop (amended by ADR-0071) |
| [ADR-0063](ADR-0063_Take_the_chapters_of_a_recording_from_its_minutes.md) | Derive recording chapters from minutes topics and timestamps | No extra model run or table |
| [ADR-0064](ADR-0064_Answer_questions_about_a_meeting_from_the_whole_transcript_and_show_the_real_lines.md) | Answer single-meeting questions from the full transcript with verified line citations | No embeddings in v1 |
| [ADR-0065](ADR-0065_Dictate_into_other_apps_without_a_language_model.md) | Dictate into other apps using rule-based cleanup without a language model | Hold shortcut, off by default; a history is kept on this Mac since ADR-0072 |
| [ADR-0066](ADR-0066_Offer_Cohere_Transcribe_as_a_trial_choice_in_its_own_process.md) | Offer Cohere Transcribe as a trial choice in its own process | `transcribe.cpp` in `mojiroku-stt` sidecar, up to 28 s windows, one line per sentence; Whisper turbo stays default and live |
| [ADR-0067](ADR-0067_Offer_Nemotron_as_a_trial_choice_to_tell_speakers_apart.md) | Offer Nemotron as a trial choice to tell speakers apart | Runs in `mojiroku-stt` for up to eight speakers; TitaNet still makes voiceprints (default since ADR-0070) |
| [ADR-0068](ADR-0068_Transcribe_a_part_again_that_lost_a_sentence.md) | Transcribe a part again that lost a sentence | Triggered on files and finished recordings when speech is dense relative to text; keeps new text only if it adds at least half the missing letters; since ADR-0077 also for a segment that repeats itself |
| [ADR-0069](ADR-0069_Ask_Whisper_for_punctuation_in_Japanese_recordings_and_keep_it_from_skipping_speech.md) | Ask Whisper for punctuation in Japanese recordings and keep it from skipping speech | Prepends a punctuated sentence before each audio window on files and finished recordings; vendored `whisper.cpp` continues after an early end and cannot jump more than 2 s ahead |
| [ADR-0070](ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md) | Tell speakers apart with Nemotron by default | Up to eight people; pyannote with clustering stays for larger meetings and falls back when Nemotron cannot be downloaded; giving pyannote the number of people does not catch up (#482) |
| [ADR-0071](ADR-0071_Translate_a_transcript_line_with_the_lines_said_just_before_it.md) | Translate a transcript line with the lines said just before it | Amends ADR-0043, ADR-0062; up to three lines, none for a text that comes twice; no Chinese-only characters in Japanese |
| [ADR-0072](ADR-0072_Keep_a_history_of_dictations_in_a_database_of_its_own.md) | Keep a history of dictations in a database of its own | Amends ADR-0065; text until the user deletes it, audio for 3 days; MCP, "Ask" and the search cannot read it |
| [ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md) | Transcribe each track of a meeting on its own while recording | Amends ADR-0017, ADR-0048; captions know their side and time (schema v16); the leak rule of ADR-0050 also works live |
| [ADR-0074](ADR-0074_Keep_the_home_page_films_in_Git_and_serve_them_through_the_Worker.md) | Keep the home page films in Git and serve them through the Worker | About 16 MB in `landing/src/films/`; the Worker answers byte ranges, because static assets ignore them and Safari needs them |
| [ADR-0075](ADR-0075_Count_which_link_brought_a_visitor_from_a_name_in_the_link.md) | Count which link brought a visitor from a name in the link | Amends ADR-0055; `?ref=` on the home page and `/download`, no cookie, no storage |
| [ADR-0076](ADR-0076_Find_the_transcript_line_of_a_decision_by_its_words.md) | Find the transcript line of a decision by its words | Compares an item of the digest with passages of one to three lines at the click; no model, nothing stored, no line below a fifth |
| [ADR-0077](ADR-0077_Add_words_to_the_final_transcript_that_only_the_live_captions_have.md) | Add words to the final transcript that only the live captions have | Amends ADR-0048, ADR-0050, ADR-0068; nothing is removed or replaced; Whisper only; needs captions with a track and times (schema v16) |
| [ADR-0078](ADR-0078_Turn_the_captured_sound_off_and_on_when_the_sound_of_a_meeting_breaks_off.md) | Turn the captured sound off and on when the sound of a meeting breaks off | Amends ADR-0017; after a stall of 0.1 s macOS can deliver exact zeros for the rest of a meeting; in the app a new stream did not help |
| [ADR-0079](ADR-0079_Change_the_bundle_ID_to_com.daichihotta.mojiroku.md) | Change the bundle ID to com.daichihotta.mojiroku | Amends ADR-0022; the app renames the data folder at its first start and leaves a link; permissions are given once more, saved keys are copied |
| [ADR-0080](ADR-0080_Keep_the_translation_model_loaded_and_translate_waiting_captions_together.md) | Keep the translation model loaded and translate waiting captions together | Amends ADR-0037, ADR-0038; `mojiroku-llm --translate-live`; no caption on the screen is skipped; other heavy work ends the sidecar first |
| [ADR-0081](ADR-0081_Ask_about_a_call_when_Zoom_or_Teams_opens_the_microphone.md) | Ask about a call when Zoom or Teams opens the microphone | Increment 2 of ADR-0026; reads the list of audio processes (macOS 14.2 and later), opens no microphone; off by default |
| [ADR-0082](ADR-0082_Use_the_names_of_the_speakers_in_minutes_made_on_this_Mac.md) | Use the names of the speakers in minutes made on this Mac | Amends ADR-0076; a cloud AI keeps getting numbers; a first name goes into saved minutes, a changed one marks them out of date |
| [ADR-0083](ADR-0083_Split_a_line_where_the_speaker_changes_between_two_sentences.md) | Split a line where the speaker changes between two sentences | Only when a transcript is made; the time of a sentence is estimated from its length; halves the characters under the wrong person |
| [ADR-0084](ADR-0084_Build_mojiroku_for_Windows_without_dictation_first.md) | Build mojiroku for Windows, without dictation at first | WASAPI loopback, Vulkan with a fallback to the CPU, Credential Manager; amended by ADR-0087, ADR-0093 |
| [ADR-0085](ADR-0085_Tell_people_at_one_microphone_apart_in_an_online_meeting.md) | Tell people at one microphone apart in an online meeting | Amends ADR-0017, ADR-0060; Nemotron only; the loudest voice is the user; voices from the loudspeakers and short ones do not count |
| [ADR-0086](ADR-0086_Do_not_move_other_lines_when_one_speaker_is_corrected.md) | Do not move other lines when one speaker is corrected | Measured for #19: rules by voiceprint break more lines than they fix; one voiceprint per speaker stays enough |
| [ADR-0087](ADR-0087_Offer_mojiroku_for_Windows_in_the_Microsoft_Store.md) | Offer mojiroku for Windows in the Microsoft Store | MSIX signed by the Store; amends ADR-0084; Claude starts the MCP server through an alias; the meetings stay when the app is removed, the models do not |
| [ADR-0088](ADR-0088_Let_the_local_model_read_twice_as_much_on_Macs_with_16_GB.md) | Let the local model read twice as much on Macs with 16 GB | The context is as large as the transcript needs, at most 65,536 tokens; 32,768 below 16 GB and on Windows |
| [ADR-0089](ADR-0089_Make_minutes_automatically_only_when_the_user_turns_it_on.md) | Make minutes automatically only when the user turns it on | Off by default; only with the local model that is on the disk; a recording goes first |
| [ADR-0090](ADR-0090_Keep_the_tracks_of_a_meeting_as_FLAC.md) | Keep the tracks of a meeting as FLAC | Amends ADR-0023; made while the app has nothing to do and read back before the WAV file goes; the file for playback stays WAV |
| [ADR-0091](ADR-0091_Record_silence_during_a_pause.md) | Record silence during a pause | The capture goes on and its sound is thrown away at once, so the times of both tracks stay right; a reminder every ten minutes |
| [ADR-0092](ADR-0092_Keep_minutes_in_a_folder_of_the_user.md) | Keep minutes in a folder of the user | Off by default. Only the folder dialog sets the folder, the app deletes no file there and writes over none that somebody changed |
| [ADR-0093](ADR-0093_Dictate_into_other_apps_on_Windows.md) | Dictate into other apps on Windows | Amends ADR-0084; right Ctrl through Raw Input, text through the clipboard, password fields through UI Automation |
| [ADR-0094](ADR-0094_Copy_the_history_to_a_folder_and_bring_back_only_what_is_missing.md) | Copy the history to a folder and bring back only what is missing | A plain folder in a place chosen each time; deleted content is not in it; bringing back adds recordings and changes none |
| [ADR-0095](ADR-0095_Remove_a_passage_by_silencing_it.md) | Remove a passage by silencing it | The audio keeps its length, the lines and captions go, the minutes stay and are marked out of date |
| [ADR-0096](ADR-0096_Answer_questions_about_several_meetings_from_their_minutes.md) | Answer questions about several meetings from their minutes | Extends ADR-0064 to recordings chosen in the history; the local model reads the minutes, there is no index |
| [ADR-0097](ADR-0097_Keep_only_the_sound_of_an_imported_video.md) | Keep only the sound of an imported video | MP4, M4V and MOV; AAC moves into an M4A file without being encoded again, other sound becomes WAV |
