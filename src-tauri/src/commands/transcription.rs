//! 文字起こし・要約コマンド（File 経路 / ローカル sidecar 要約 / クラウド BYOK 要約）。

use super::*;
use crate::jobs::JobQueue;
use crate::settings;
use tauri::State;

/// 土台の連結確認用コマンド。frontend の invoke('health') → ここ → mojiroku-core。
#[tauri::command]
pub(crate) fn health() -> String {
    mojiroku_core::health()
}

#[derive(serde::Serialize)]
pub(crate) struct TranscriptionModelChoice {
    file: String,
    label: String,
    size: String,
    downloaded: bool,
}

#[derive(serde::Serialize)]
pub(crate) struct TranscriptionModelInfo {
    default_file: String,
    choices: Vec<TranscriptionModelChoice>,
    live_ready: bool,
}

#[tauri::command]
pub(crate) fn transcription_model_info(app: AppHandle) -> Result<TranscriptionModelInfo, String> {
    use mojiroku_core::models::{whisper_model_downloaded, DEFAULT_WHISPER_MODEL, WHISPER_MODELS};
    let models_dir = resolve_models_dir(&app)?;
    Ok(TranscriptionModelInfo {
        default_file: DEFAULT_WHISPER_MODEL.to_string(),
        live_ready: mojiroku_core::models::live_transcription_models_ready(&models_dir),
        choices: WHISPER_MODELS
            .iter()
            .map(|model| TranscriptionModelChoice {
                file: model.file.to_string(),
                label: model.label.to_string(),
                size: if model.size_bytes < 1_000_000_000 {
                    format!("{:.0} MB", model.size_bytes as f64 / 1_000_000.0)
                } else {
                    format!("{:.2} GB", model.size_bytes as f64 / 1_000_000_000.0)
                },
                downloaded: whisper_model_downloaded(model, &models_dir),
            })
            .collect(),
    })
}

/// Download the fixed live-preview models without changing the offline selection.
#[tauri::command]
pub(crate) async fn download_live_transcription_models(app: AppHandle) -> Result<(), String> {
    let models_dir = resolve_models_dir(&app)?;
    // Offline jobs write to the same cache. Share their lock to avoid .part-file races.
    let _permit = acquire_heavy_job(&app, "model://progress").await;
    tauri::async_runtime::spawn_blocking(move || {
        let progress =
            |done, total| emit_progress(&app, "model://progress", "download", done, total);
        mojiroku_core::models::ensure_live_transcription_models(&models_dir, Some(&progress))
            .map_err(core_err)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// What the Settings screen shows: the summary model automatic picks for this Mac, plus
/// the models it can switch to. The explicit choice itself lives in `Settings`
/// (`local_summary_model`), which the UI already holds, so it is not repeated here.
///
/// This is the lifeline against hard-coded strings in the UI. `SettingsView.tsx` used to
/// say `"Qwen2.5-7B Q4_K_M" / "4.4GB"` verbatim. Once the shipped model depends on the
/// Mac's memory (ADR-0030) that text is a lie for many users. Returning the actual
/// selection keeps the display from drifting again.
///
/// `choices` holds **adopted catalog entries only**. Unadopted models are not offered:
/// core would fall back to auto anyway, so the row would look selectable but do nothing.
#[derive(serde::Serialize)]
pub(crate) struct SummaryModelInfo {
    /// What automatic picks (model already on disk first, then tier). This runs when the
    /// explicit choice is empty, and it is what the UI must show the moment the user
    /// switches back to automatic. Sent as a full entry rather than a file name because
    /// auto may resolve to a model on disk that is not in `choices` (a hand-placed,
    /// unadopted file).
    auto: SummaryModelChoice,
    /// Switch targets: adopted models only, in ascending tier order.
    choices: Vec<SummaryModelChoice>,
}

/// One summary model as the Settings screen sees it.
#[derive(serde::Serialize)]
pub(crate) struct SummaryModelChoice {
    /// e.g. `Qwen3.5-9B-Q4_K_M.gguf`.
    file: String,
    /// e.g. `Qwen3.5-9B Q4_K_M` (extension dropped, quantization split off for display).
    label: String,
    /// Display size, e.g. `5.7GB`.
    size: String,
    /// Already on this Mac. If not, the next summary downloads it.
    downloaded: bool,
    tier: mojiroku_core::models::SummaryTier,
    /// Above this Mac's tier. **Still selectable**: Issue #30 asks that the user can go
    /// up "after being shown the re-download size". The UI attaches a warning.
    exceeds_tier: bool,
}

/// `Qwen3.5-9B-Q4_K_M.gguf` → `Qwen3.5-9B Q4_K_M` (only the last `-Q…` becomes a space).
fn summary_model_label(file: &str) -> String {
    let stem = file.trim_end_matches(".gguf");
    match stem.rfind("-Q") {
        Some(i) => format!("{} {}", &stem[..i], &stem[i + 1..]),
        None => stem.to_string(),
    }
}

/// Display size in decimal GB (`5.7GB`), matching the download progress display.
fn summary_model_size(bytes: u64) -> String {
    format!("{:.1}GB", bytes as f64 / 1_000_000_000.0)
}

#[tauri::command]
pub(crate) fn summary_model_info(app: AppHandle) -> Result<SummaryModelInfo, String> {
    use mojiroku_core::models::{
        select_summary_model, tier_for_memory, SummaryModel, SUMMARY_MODELS,
    };
    let models_dir = resolve_models_dir(&app)?;
    let mem = mojiroku_core::hardware::total_memory_bytes();
    let tier = tier_for_memory(mem);
    let entry = |c: &SummaryModel| SummaryModelChoice {
        file: c.file.to_string(),
        label: summary_model_label(c.file),
        size: summary_model_size(c.size_bytes),
        downloaded: models_dir.join(c.file).exists(),
        tier: c.tier,
        exceeds_tier: c.tier > tier,
    };
    Ok(SummaryModelInfo {
        auto: entry(select_summary_model(mem, &models_dir)),
        choices: SUMMARY_MODELS
            .iter()
            .filter(|c| c.adopted)
            .map(&entry)
            .collect(),
    })
}

/// 音声ファイル → 文字起こしジョブを投入（ADR-0024 非同期フリップ）。
/// 原本を `recordings/<id>.<ext>` へ確定コピー（**ワーカーの STT 入力になる正本**）してから
/// 録音行（transcript 無し）を作りジョブを積み、**即座に返す**。STT/話者分離はワーカーが 1 本ずつ回す。
/// 呼び出し側は `recording_id` で DetailView へ遷移し、`job://update` で進捗を追う。
/// `record_only=true`（増分5「音声だけ保存」）は録音行だけ作ってジョブは積まず、後で処理する。
#[tauri::command]
pub(crate) async fn transcribe_file(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    queue: State<'_, JobQueue>,
    path: String,
    diarize: bool,
    record_only: bool,
) -> Result<StartJobResult, String> {
    let id = uuid::Uuid::new_v4().to_string();

    // 原本を recordings/<id>.<ext> へ複製する。フリップ後はワーカーがこのコピーを STT で読むため、
    // **成功は必須**（旧 best-effort から致命へ格上げ）。失敗したら録音行もジョブも作らず即エラー
    // ＝ orphan（音声の無い doomed 録音）を残さない。再エンコードせず拡張子を保持
    // （2h の m4a を WAV 化すると肥大するため）。
    copy_recording_original(&app, &id, &path).await?;

    // duration は enqueue 時 0（暫定）。ジョブ完了の replace_transcript で最終 segment 末尾へ確定。
    let title = std::path::Path::new(&path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string());
    let recording = mojiroku_core::Recording {
        id: id.clone(),
        source_type: mojiroku_core::SourceType::File,
        title,
        duration_ms: 0,
        sample_rate: mojiroku_core::audio::WHISPER_SAMPLE_RATE,
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    insert_recording_and_maybe_enqueue(&app, &store, &queue, &recording, diarize, record_only, None)
}

/// 保存した要約と、その行の id（「元に戻す」がこの版だけを消すため。Issue #287）。
#[derive(serde::Serialize)]
pub(crate) struct SavedSummary {
    #[serde(flatten)]
    summary: mojiroku_core::Summary,
    summary_id: i64,
}

/// 文字起こし結果 → 要約/議事録（Phase 1b・ローカル既定）。
/// ggml 衝突回避のため、ローカル要約は別バイナリ `mojiroku-llm`（sidecar）で実行する（ADR-0007）。
/// 本体は LLM モデルを確保し、プロンプトを temp に書いて sidecar に渡し、stdout を受け取る。
///
/// 作り直しは「やめる」（`cancel_summarize`・Issue #223）で止められる。止めると sidecar を止め、
/// 保存しないので前の議事録が残る。結果は `summarize.cancelled`（エラー表示はしない）。
#[tauri::command]
pub(crate) async fn summarize(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    cancels: State<'_, SummarizeCancels>,
    transcript: mojiroku_core::Transcript,
    recording_id: String,
    template_id: String,
) -> Result<SavedSummary, String> {
    let ticket = cancels.0.begin(&recording_id);
    let sidecar_running = std::sync::atomic::AtomicBool::new(false);
    let stop = SidecarStop {
        ticket: &ticket,
        running: &sidecar_running,
    };
    let work = summarize_until_saved(&app, &store, &stop, transcript, recording_id, template_id);
    until_cancelled(&stop, SUMMARIZE_CANCELLED, work).await
}

/// Runs `work` to its end, or ends with `cancelled` after a stop. Waits for a running sidecar to exit.
pub(crate) async fn until_cancelled<T>(
    stop: &SidecarStop<'_>,
    cancelled: &'static str,
    work: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::pin!(work);
    let mut poll = tokio::time::interval(std::time::Duration::from_millis(100));
    let mut stopping = false;
    loop {
        tokio::select! {
            result = &mut work => {
                return match result {
                    Err(_) if stop.ticket.is_cancelled() => Err(cancelled.into()),
                    other => other,
                };
            }
            _ = poll.tick(), if !stopping => if stop.ticket.is_cancelled() {
                // While the sidecar runs, `run_sidecar_bounded` kills it and returns only after
                // it has exited, so the heavy-job permit (and the model's memory) is freed after
                // the process is gone (AGENTS.md: one ML job at a time). Before that, dropping
                // `work` is safe: it is waiting for the permit or a download. A download in
                // spawn_blocking finishes on its own and stays cached.
                if !stop.running.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err(cancelled.into());
                }
                stopping = true;
            },
        }
    }
}

/// Lets `summarize` stop the local sidecar and still wait for it to exit (Issue #223).
pub(crate) struct SidecarStop<'a> {
    pub(crate) ticket: &'a mojiroku_core::cancel::Ticket<'a>,
    /// True from just before the sidecar is spawned until it has exited.
    pub(crate) running: &'a std::sync::atomic::AtomicBool,
}

/// Clears [`SidecarStop::running`] on every return path.
struct RunningFlag<'a>(Option<&'a std::sync::atomic::AtomicBool>);
impl Drop for RunningFlag<'_> {
    fn drop(&mut self) {
        if let Some(flag) = self.0 {
            flag.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

/// `summarize` の結果（止めたとき）。キーではないので画面は何も出さない。
pub(crate) const SUMMARIZE_CANCELLED: &str = "summarize.cancelled";

/// 録音ごとの「やめる」フラグ（Issue #223）。
#[derive(Default)]
pub(crate) struct SummarizeCancels(pub(crate) mojiroku_core::cancel::Registry);

/// 実行中の議事録・要約の作成をやめる。動いていなければ何もしない（false）。
#[tauri::command]
pub(crate) fn cancel_summarize(cancels: State<'_, SummarizeCancels>, recording_id: String) -> bool {
    cancels.0.cancel(&recording_id)
}

/// 作り直しを元に戻す（Issue #223）: 最新の版を消し、1 つ前の版を返す。前の版が無いとき、
/// または最新の版が `summary_id`（その作り直しで保存した行）でないときは何もせず None（Issue #287）。
#[tauri::command]
pub(crate) fn restore_previous_summary(
    store: State<'_, SqliteStore>,
    recording_id: String,
    template_id: String,
    summary_id: i64,
) -> Result<Option<mojiroku_core::Summary>, String> {
    store
        .restore_previous_summary(&recording_id, &template_id, summary_id)
        .map_err(|e| e.to_string())
}

/// 議事録のやることを済みにする / 戻す（Issue #337）。`index` の位置のやることが `text` でなければ
/// （作り直された）何もせず `error.action_item.changed`。
#[tauri::command]
pub(crate) fn set_action_item_done(
    store: State<'_, SqliteStore>,
    recording_id: String,
    template_id: String,
    index: usize,
    text: String,
    done: bool,
) -> Result<(), String> {
    store
        .set_action_item_done(&recording_id, &template_id, index, &text, done)
        .map_err(core_err)
}

/// 全録音のまだ済みでないやること（各テンプレートの最新版だけ。新しい録音が先。Issue #342）。
#[tauri::command]
pub(crate) fn list_open_action_items(
    store: State<'_, SqliteStore>,
) -> Result<Vec<mojiroku_core::store::OpenActionItem>, String> {
    store.list_open_action_items().map_err(core_err)
}

/// 録音が属する定例の決まったことと未完了のやること（Issue #421）。定例でなければ `None`。
#[tauri::command]
pub(crate) fn series_digest(
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<Option<mojiroku_core::store::SeriesDigest>, String> {
    store.series_digest(&recording_id).map_err(core_err)
}

async fn summarize_until_saved(
    app: &AppHandle,
    store: &SqliteStore,
    stop: &SidecarStop<'_>,
    transcript: mojiroku_core::Transcript,
    recording_id: String,
    template_id: String,
) -> Result<SavedSummary, String> {
    let app = app.clone();
    // The text this summary is made from. The save compares it with the stored lines, so a
    // line edited or moved meanwhile marks the summary out of date (Issue #309).
    let source = transcript.clone();
    // A cancel that lands between the last poll and the save must still keep the old minutes.
    let not_cancelled = || {
        stop.ticket
            .check()
            .map_err(|_| SUMMARIZE_CANCELLED.to_string())
    };
    // 要約エンジン設定を読む。cloud（BYOK）ならクラウド経路へ分岐する。
    // 以降のローカル sidecar 経路は従来どおり（純加算ブランチ＝ローカル経路は不変）。
    let cfg = load_settings(&app)?;
    // 要約の出力言語（テンプレ instruction・プロンプトのマーカー・sidecar/BYOK の
    // システムプロンプトに反映）。未設定の旧 settings.json は ja。
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());
    // Resolved once, before any download or provider call, so a template edited meanwhile
    // cannot mix two texts and an unknown id never becomes the minutes (Issue #318).
    let template =
        mojiroku_core::summarize::load_template(&resolve_app_data_dir(&app)?, &template_id, lang)
            .map_err(core_err)?;
    if cfg.engine == "cloud" {
        let mut summary =
            summarize_cloud(&app, Some(&recording_id), transcript, template, &cfg).await?;
        not_cancelled()?;
        let (summary_id, stale) = store
            .save_summary_for_transcript(&recording_id, &summary, &source)
            .map_err(|e| e.to_string())?;
        summary.stale = stale;
        summary.action_items = store.action_items(summary_id).map_err(core_err)?;
        return Ok(SavedSummary {
            summary,
            summary_id,
        });
    }

    let prompt = mojiroku_core::summarize::build_prompt(&transcript, &template, lang);
    let run = SummaryModelRun {
        recording_id: &recording_id,
        event: "summarize://progress",
        stage: "summarize",
        prompt,
        lang,
        max_tokens: None,
    };
    let (stdout, omitted) = run_summary_model(&app, &cfg, run, stop).await?;
    let mut content = mojiroku_core::summarize::tidy_local_output(&stdout);
    // Say which part of a long recording the summary leaves out (Issue #399). The note is
    // part of the text, so the screen, exports and MCP show it as they are.
    if let Some(range) = omitted.and_then(|(start, end)| {
        mojiroku_core::summarize::omitted_time_range(&source, &template, lang, start, end)
    }) {
        content = mojiroku_core::summarize::with_omission_note(&content, range, lang);
    }
    // The minutes' to-dos also become action items (Issue #222).
    let mut summary = mojiroku_core::summarize::finish_summary(&template, content);
    // 同一 recording に要約を追加保存（同期メソッドで .await を跨がない）。
    not_cancelled()?;
    let (summary_id, stale) = store
        .save_summary_for_transcript(&recording_id, &summary, &source)
        .map_err(|e| e.to_string())?;
    summary.stale = stale;
    // The to-dos as stored, so the screen shows the done state a redo carried over (#337).
    summary.action_items = store.action_items(summary_id).map_err(core_err)?;
    Ok(SavedSummary {
        summary,
        summary_id,
    })
}

/// One run of the local summary model.
pub(crate) struct SummaryModelRun<'a> {
    pub(crate) recording_id: &'a str,
    /// The event for the progress, such as "summarize://progress".
    pub(crate) event: &'static str,
    /// The stage sent when the model starts, such as "summarize".
    pub(crate) stage: &'static str,
    pub(crate) prompt: String,
    pub(crate) lang: mojiroku_core::lang::Lang,
    pub(crate) max_tokens: Option<u32>,
}

/// Returns the output of the model and the byte range of the prompt it did not read.
///
/// The model reservation and the heavy-job permit are held until the sidecar has exited.
pub(crate) async fn run_summary_model(
    app: &AppHandle,
    cfg: &settings::Settings,
    run: SummaryModelRun<'_>,
    stop: &SidecarStop<'_>,
) -> Result<(String, Option<(usize, usize)>), String> {
    let models_dir = resolve_models_dir(app)?;
    // Keep this summary's model from being deleted in Settings while it waits or runs (#225).
    // Same choice as the download below makes.
    // Shared with the download below: a stop drops this copy, but a download that keeps
    // running in spawn_blocking keeps the file reserved until it ends.
    let model_reservation = std::sync::Arc::new(
        app.state::<crate::model_downloads::ModelReservations>()
            .reserve(
                mojiroku_core::models::select_summary_model_with(
                    cfg.requested_local_summary_model(),
                    mojiroku_core::hardware::total_memory_bytes(),
                    &models_dir,
                )
                .file,
            ),
    );
    let download_reservation = std::sync::Arc::clone(&model_reservation);

    // 重い ML ジョブを直列化: ローカル要約 sidecar は 4.4GB モデルを積むため、
    // 文字起こし/話者分離と同時に走らせない（メモリ枯渇によるクラッシュ/フリーズ予防）。
    // permit は sidecar 完了まで保持する。
    let _heavy_permit = acquire_heavy_job_for(app, run.event, Some(run.recording_id)).await;

    // 1) LLM モデル確保（必要なら DL, blocking）
    // The explicit switch from Settings; empty = automatic. Owned because the closure moves.
    let requested = cfg.requested_local_summary_model().map(str::to_owned);
    let app_dl = app.clone();
    let event = run.event;
    let recording_id = run.recording_id.to_owned();
    let model_path =
        tauri::async_runtime::spawn_blocking(move || -> Result<std::path::PathBuf, String> {
            let _reserved = download_reservation;
            // The PR harness prefetches and verifies this fixture. Keep the real
            // template, sidecar, SQLite write and live-worker handoff under test.
            #[cfg(feature = "ci-small-summary")]
            if std::env::var("MOJIROKU_CI_SMALL_SUMMARY").as_deref() == Ok("1") {
                return Ok(models_dir.join("qwen2.5-0.5b-instruct-q4_k_m.gguf"));
            }
            let dl_cb = |done: u64, total: Option<u64>| {
                emit_progress_for(
                    &app_dl,
                    event,
                    Some(&recording_id),
                    "download_llm",
                    done,
                    total,
                )
            };
            // Pick the summary model for this Mac (ADR-0030).
            //
            // Precedence: explicit choice in Settings → model already on disk → tier.
            // The cached model wins over the tier: `select_summary_model` checks the
            // cache first, so a user who already has 7B never gets a multi-GB re-download.
            // The tier only matters on a fresh install. Switching is an explicit action in
            // Settings, and only then does the setting beat the cache
            // (`select_summary_model_with`).
            let model = mojiroku_core::models::select_summary_model_with(
                requested.as_deref(),
                mojiroku_core::hardware::total_memory_bytes(),
                &models_dir,
            );
            let model_path = mojiroku_core::models::ensure_model(
                model.file,
                &mojiroku_core::models::summary_model_url(model.file),
                &models_dir,
                Some(&dl_cb),
            )
            .map_err(core_err)?;
            Ok(model_path)
        })
        .await
        .map_err(|e| e.to_string())??;

    emit_progress_for(app, run.event, Some(run.recording_id), run.stage, 0, None);
    let (stdout, stderr) = run_local_llm_output(
        app,
        &model_path,
        &run.prompt,
        run.lang,
        run.max_tokens,
        Some(stop),
    )
    .await?;
    drop(model_reservation);
    Ok((stdout, omitted_bytes(&stderr)))
}

/// タイトル生成で sidecar に許す最大トークン数。プロンプトの調整（Issue #4）はこの値で測った。
pub(crate) const TITLE_MAX_TOKENS: u32 = 48;

/// 手元にある要約モデルのパス（設定の選択を尊重し、ダウンロードはしない）。無ければ `None`。
pub(crate) fn cached_summary_model_path(
    app: &AppHandle,
    models_dir: &std::path::Path,
) -> Result<Option<std::path::PathBuf>, String> {
    let cfg = load_settings(app)?;
    Ok(mojiroku_core::models::cached_summary_model(
        cfg.requested_local_summary_model(),
        mojiroku_core::hardware::total_memory_bytes(),
        models_dir,
    )
    .map(|m| models_dir.join(m.file)))
}

/// 詳細画面の「タイトルを生成」（Issue #4）。利用者の明示の操作なので、要約と同じエンジン設定に
/// 従う（クラウド設定ならクラウドへ送る）。ローカルは手元の要約モデルを使い、無ければダウンロードを
/// 始めずにエラーを返す。成功したら保存して新しいタイトルを返す。
///
/// 自動生成（`jobs.rs` の title ジョブ）とは違い、既定名以外のタイトルも置き換える。
#[tauri::command]
pub(crate) async fn generate_title(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<String, String> {
    let cfg = load_settings(&app)?;
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());
    let detail = store
        .get_recording_detail(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "error.recording.not_found".to_string())?;
    let original_title = detail.recording.title;
    let transcript = detail.transcript;
    if transcript.segments.is_empty() {
        return Err("error.job.no_transcript".to_string());
    }

    let raw = if cfg.engine == "cloud" {
        let template = mojiroku_core::summarize::title_template(lang);
        summarize_cloud(&app, None, transcript, template, &cfg)
            .await?
            .content
    } else {
        let models_dir = resolve_models_dir(&app)?;
        let model_path = cached_summary_model_path(&app, &models_dir)?
            .ok_or_else(|| "error.title.model_missing".to_string())?;
        // Keep the model from being deleted in Settings while the title waits or runs (#225).
        let _model_reservation = app
            .state::<crate::model_downloads::ModelReservations>()
            .reserve(
                model_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
        let _heavy_permit = acquire_heavy_job(&app, "title://progress").await;
        let prompt = mojiroku_core::summarize::build_title_prompt(&transcript, lang);
        run_local_llm(
            &app,
            &model_path,
            &prompt,
            lang,
            Some(TITLE_MAX_TOKENS),
            None,
        )
        .await
        .map_err(|e| {
            e.replacen(
                "error.summarize.sidecar_failed",
                "error.title.sidecar_failed",
                1,
            )
        })?
    };

    let title = mojiroku_core::summarize::sanitize_title(&raw, lang)
        .ok_or_else(|| "error.title.not_generated".to_string())?;
    // 生成の間に別の画面で名前を変えていたら、そちらを残す。
    let current_title = store
        .get_recording_detail(&recording_id)
        .map_err(|e| e.to_string())?
        .and_then(|d| d.recording.title);
    if current_title != original_title {
        return Err("error.title.changed".to_string());
    }
    store
        .rename_recording(&recording_id, Some(&title))
        .map_err(|e| e.to_string())?;
    Ok(title)
}

/// ローカル LLM sidecar 1 回の上限時間（要約・タイトル生成で共通）。測った値ではなく、固まった
/// sidecar が重い処理の許可（HEAVY_ML_JOB）を持ち続けないための上限。プロンプトは最大
/// N_CTX = 32,768 トークン・出力は既定 2,048 トークンで、メモリに余裕の無い Mac でも長い会議の要約が
/// 打ち切られないよう、ライブ翻訳（1 行 30 秒）よりずっと長く取る。
const LOCAL_LLM_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// 上限時間で打ち切ったときの詳細キー（`error.summarize.sidecar_failed: <これ>` の形で返す）。
const LOCAL_LLM_TIMEOUT_DETAIL: &str = "error.summarize.timeout";

/// sidecar の終了コードと出力（`Command::output` と同じ形）。
struct SidecarOutput {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// 行単位のイベントを 1 行ぶん足す。tauri-plugin-shell の行には改行（`\n` か `\r`）が
/// 付いたまま届くので、そのまま足す。改行で終わらない最後の行にだけ `\n` を補う。
/// `\r\n` が読み込みの境目で `\r` と `\n` に分かれて届くこともあるので、`\r` で終わる行にも足さない。
/// 以前は毎回 `\n` を足していたため、sidecar の出力の改行がすべて二重になっていた（Issue #167）。
fn push_line(buf: &mut Vec<u8>, line: &[u8]) {
    buf.extend_from_slice(line);
    if !matches!(line.last(), Some(b'\n' | b'\r')) {
        buf.push(b'\n');
    }
}

/// `Command::output` と同じように出力を集めるが、`timeout` を過ぎたら sidecar を止める。
/// 止めたあともプロセスの終了（`Terminated`）を待ってから返すので、呼び出し側が持つ重い処理の
/// 許可が、まだ動いているプロセスを残したまま返ることはない。
async fn run_sidecar_bounded(
    command: tauri_plugin_shell::process::Command,
    timeout: std::time::Duration,
    stop: Option<&SidecarStop<'_>>,
) -> Result<SidecarOutput, String> {
    use tauri_plugin_shell::process::CommandEvent;

    let _running = RunningFlag(stop.map(|s| s.running));
    if let Some(s) = stop {
        s.running.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    let (mut events, child) = command.spawn().map_err(|e| e.to_string())?;
    let mut child = crate::live_translation::ChildGuard(Some(child));
    let mut output = SidecarOutput {
        code: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let mut timed_out = false;
    let mut stopped = false;
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);
    let mut poll = tokio::time::interval(std::time::Duration::from_millis(100));
    loop {
        tokio::select! {
            _ = &mut deadline, if !timed_out => {
                timed_out = true;
                child.kill();
            }
            // Stop: kill, then keep reading until the process has exited.
            _ = poll.tick(), if stop.is_some() && !stopped => {
                if stop.is_some_and(|s| s.ticket.is_cancelled()) {
                    stopped = true;
                    child.kill();
                }
            }
            event = events.recv() => match event {
                Some(CommandEvent::Stdout(line)) => push_line(&mut output.stdout, &line),
                Some(CommandEvent::Stderr(line)) => push_line(&mut output.stderr, &line),
                Some(CommandEvent::Terminated(status)) => {
                    child.0 = None;
                    output.code = status.code;
                }
                Some(_) => {}
                // 出力の読み取りと終了の通知がすべて済むとチャネルが閉じる。
                None => break,
            },
        }
    }
    if stopped {
        return Err(SUMMARIZE_CANCELLED.into());
    }
    if timed_out {
        return Err(format!(
            "error.summarize.sidecar_failed: {LOCAL_LLM_TIMEOUT_DETAIL}"
        ));
    }
    Ok(output)
}

/// ローカル要約 sidecar（`mojiroku-llm`, ADR-0007）を 1 回実行して標準出力を返す。要約とタイトル生成で共通。
/// 呼び出し側が重い処理の許可（HEAVY_ML_JOB）を持っていること。`max_tokens` を省くと sidecar の既定。
/// [`LOCAL_LLM_TIMEOUT`] を過ぎたら sidecar を止めてエラーを返す。
pub(crate) async fn run_local_llm(
    app: &AppHandle,
    model_path: &std::path::Path,
    prompt: &str,
    lang: mojiroku_core::lang::Lang,
    max_tokens: Option<u32>,
    stop: Option<&SidecarStop<'_>>,
) -> Result<String, String> {
    run_local_llm_output(app, model_path, prompt, lang, max_tokens, stop)
        .await
        .map(|(stdout, _)| stdout)
}

/// The byte range of the prompt `mojiroku-llm` left out, from its
/// `[mojiroku-llm] omitted bytes START..END` line on stderr. `None` without a valid line.
fn omitted_bytes(stderr: &str) -> Option<(usize, usize)> {
    stderr.lines().find_map(|line| {
        let (start, end) = line
            .trim()
            .strip_prefix("[mojiroku-llm] omitted bytes ")?
            .split_once("..")?;
        let (start, end) = (start.parse().ok()?, end.parse().ok()?);
        (start < end).then_some((start, end))
    })
}

/// [`run_local_llm`] that also returns the sidecar's stderr.
async fn run_local_llm_output(
    app: &AppHandle,
    model_path: &std::path::Path,
    prompt: &str,
    lang: mojiroku_core::lang::Lang,
    max_tokens: Option<u32>,
    stop: Option<&SidecarStop<'_>>,
) -> Result<(String, String), String> {
    use tauri_plugin_shell::ShellExt;

    // プロンプトは temp ファイルで渡す（巨大な文字起こしを引数で渡さない）。呼び出しごとに別名で
    // 新規作成し（0600）、この関数を抜けると消える。
    let prompt_file = crate::live_translation::PromptFile::create(prompt)
        .map_err(|_| "error.summarize.sidecar_failed: prompt file".to_string())?;

    let mut args = vec![
        model_path.to_string_lossy().to_string(),
        prompt_file.0.to_string_lossy().to_string(),
    ];
    if let Some(n) = max_tokens {
        args.push(n.to_string());
    }
    args.push("--lang".to_string());
    args.push(lang.code().to_string());
    // 思考モデル（Qwen3 系）には `--no-think` が要る。渡さないと**英語の
    // `<think>` ブロックがそのまま stdout に出て**、利用者には議事録の代わりに
    // 思考トレースが見える（2026-08-30 に実測）。
    //
    // 無条件に渡してはいけない。このフラグはプロンプトに `<think></think>` を
    // 足すので、思考しないモデルでは出力が変わる（Qwen2.5 で文言が変化した）。
    // 渡すかどうかはモデルの属性（`SummaryModel::thinking`）が決める。
    if mojiroku_core::models::needs_no_think(
        &model_path.file_name().unwrap_or_default().to_string_lossy(),
    ) {
        args.push("--no-think".to_string());
    }

    let command = app
        .shell()
        .sidecar("mojiroku-llm")
        .map_err(|e| e.to_string())?
        .args(args);
    let output = run_sidecar_bounded(command, LOCAL_LLM_TIMEOUT, stop).await?;
    drop(prompt_file);
    if output.code != Some(0) {
        return Err(format!(
            "error.summarize.sidecar_failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok((
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

/// クラウド（BYOK）要約。鍵はキーチェーンから Rust 内で直接取得し、webview へ往復させない。
/// ⚠️ BYOK 利用時はデータが端末外（各プロバイダ）へ送信される（プライバシーのトレードオフ）。
async fn summarize_cloud(
    app: &AppHandle,
    recording_id: Option<&str>,
    transcript: mojiroku_core::Transcript,
    template: mojiroku_core::SummaryTemplate,
    cfg: &settings::Settings,
) -> Result<mojiroku_core::Summary, String> {
    use mojiroku_core::summarize::{AnthropicSummarizer, OpenAiSummarizer, SummarizeProvider};

    let model = cfg.effective_model(); // 空文字を API に送らない（既定へ解決済み）
    let provider = cfg.provider.clone();
    let key_name = secrets::byok_key_name(&provider);
    // 要約の出力言語（テンプレ instruction・システムプロンプトに反映）。
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());

    emit_progress_for(
        app,
        "summarize://progress",
        recording_id,
        "summarize",
        0,
        None,
    );

    // キーチェーン取得（許可ダイアログでブロックし得る）と ureq はどちらも blocking。
    // tokio ワーカーをブロックしないよう spawn_blocking で一括して回す。
    tauri::async_runtime::spawn_blocking(move || -> Result<mojiroku_core::Summary, String> {
        let api_key = get_secret_or_error(&key_name, "error.summarize.api_key_missing")?;
        let result = match provider.as_str() {
            "openai" => OpenAiSummarizer {
                api_key,
                model,
                lang,
            }
            .summarize(&transcript, &template),
            _ => AnthropicSummarizer {
                api_key,
                model,
                lang,
            }
            .summarize(&transcript, &template),
        };
        result.map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use tauri_plugin_shell::ShellExt;

    fn test_app() -> tauri::App<tauri::test::MockRuntime> {
        tauri::test::mock_builder()
            .plugin(tauri_plugin_shell::init())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap()
    }

    /// push_line: 届いた改行はそのまま残し、改行の無い最後の行にだけ `\n` を補う（Issue #167）。
    #[test]
    fn push_line_keeps_line_endings_without_doubling() {
        let mut buf = Vec::new();
        for line in [&b"a\n"[..], b"b\r", b"\n", b"c"] {
            push_line(&mut buf, line);
        }
        assert_eq!(buf, b"a\nb\r\nc\n");
    }

    /// omitted_bytes: only a whole `omitted bytes` line counts, wherever it is among the logs.
    #[test]
    fn omitted_bytes_reads_only_a_valid_line() {
        let logs = "[mojiroku-llm] prompt 40000 tokens > 30000 -> 組み直す\n\
                    [mojiroku-llm] omitted bytes 1200..56000\n\
                    [mojiroku-llm] prompt tokens = 29000 (overhead 300)\n";
        assert_eq!(omitted_bytes(logs), Some((1200, 56000)));
        assert_eq!(
            omitted_bytes("[mojiroku-llm] omitted bytes 3..9"),
            Some((3, 9))
        );
        assert_eq!(
            omitted_bytes("[mojiroku-llm] prompt tokens = 900 (overhead 300)\n"),
            None
        );
        assert_eq!(omitted_bytes(""), None);
        for broken in [
            "[mojiroku-llm] omitted bytes 12..",
            "[mojiroku-llm] omitted bytes ..40",
            "[mojiroku-llm] omitted bytes a..b",
            "[mojiroku-llm] omitted bytes 12-40",
            "[mojiroku-llm] omitted bytes 40..12",
            "[mojiroku-llm] omitted bytes -1..40",
            "omitted bytes 12..40",
        ] {
            assert_eq!(omitted_bytes(broken), None, "{broken}");
        }
    }

    /// run_sidecar_bounded: 出力と終了コードは `Command::output` と同じ形で返し、上限時間を過ぎたら止める。
    #[tokio::test]
    async fn sidecar_output_is_collected_and_timeout_is_bounded() {
        let app = test_app();
        let output = run_sidecar_bounded(
            app.shell()
                .command("/bin/sh")
                .args(["-c", "printf 'a\\nb'; printf err >&2; exit 3"]),
            Duration::from_secs(3),
            None,
        )
        .await
        .unwrap();
        assert_eq!(output.code, Some(3));
        assert_eq!(output.stdout, b"a\nb\n");
        assert_eq!(output.stderr, b"err\n");

        let started = Instant::now();
        let result = run_sidecar_bounded(
            app.shell().command("/bin/sh").args(["-c", "exec sleep 30"]),
            Duration::from_millis(20),
            None,
        )
        .await;
        assert_eq!(
            result.err().as_deref(),
            Some("error.summarize.sidecar_failed: error.summarize.timeout")
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// Stop (Issue #223): the sidecar is killed, and the call returns only after it has exited,
    /// with the running flag cleared.
    #[tokio::test]
    async fn stopped_sidecar_is_killed_and_waited_for() {
        let app = test_app();
        let registry = mojiroku_core::cancel::Registry::default();
        let ticket = registry.begin("rec");
        let running = std::sync::atomic::AtomicBool::new(false);
        let stop = SidecarStop {
            ticket: &ticket,
            running: &running,
        };
        assert!(registry.cancel("rec"));
        let started = Instant::now();
        let result = run_sidecar_bounded(
            app.shell().command("/bin/sh").args(["-c", "exec sleep 30"]),
            Duration::from_secs(60),
            Some(&stop),
        )
        .await;
        assert_eq!(result.err().as_deref(), Some(SUMMARIZE_CANCELLED));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!running.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// until_cancelled (Issue #410): a stop before the sidecar runs returns at once; a stop
    /// while it runs waits for the work, and an error of the work then becomes `cancelled`.
    #[tokio::test]
    async fn until_cancelled_returns_or_waits_for_the_sidecar() {
        use std::sync::atomic::{AtomicBool, Ordering};
        const CANCELLED: &str = "test.cancelled";
        let registry = mojiroku_core::cancel::Registry::default();
        let ticket = registry.begin("rec");
        let running = AtomicBool::new(false);
        let stop = SidecarStop {
            ticket: &ticket,
            running: &running,
        };

        // Ends normally.
        let result = until_cancelled(&stop, CANCELLED, async { Ok::<_, String>(1) }).await;
        assert_eq!(result, Ok(1));

        // Stop before the sidecar runs: the work is dropped.
        assert!(registry.cancel("rec"));
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            until_cancelled(
                &stop,
                CANCELLED,
                std::future::pending::<Result<i32, String>>(),
            ),
        )
        .await
        .expect("a stop before the sidecar returns at once");
        assert_eq!(result.err().as_deref(), Some(CANCELLED));

        // Stop while the sidecar runs: the work ends first.
        running.store(true, Ordering::SeqCst);
        let started = Instant::now();
        let result = until_cancelled(&stop, CANCELLED, async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            running.store(false, Ordering::SeqCst);
            Ok::<_, String>(2)
        })
        .await;
        assert_eq!(result, Ok(2));
        assert!(started.elapsed() >= Duration::from_millis(300));

        // An error of the work after a stop becomes `cancelled`.
        running.store(true, Ordering::SeqCst);
        let result = until_cancelled(&stop, CANCELLED, async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            running.store(false, Ordering::SeqCst);
            Err::<i32, _>("error.summarize.sidecar_failed: killed".to_string())
        })
        .await;
        assert_eq!(result.err().as_deref(), Some(CANCELLED));
    }
}
