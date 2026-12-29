//! File transcription and local or cloud summary commands.

use super::*;
use crate::jobs::JobQueue;
use crate::settings;
use tauri::State;

/// Check the frontend invoke path.
#[tauri::command]
pub(crate) fn health() -> String {
    mojiroku_core::health()
}

/// The bundled `mojiroku-stt` program that runs the Cohere model (ADR-0066) and the Nemotron one
/// (ADR-0067). Tauri puts it beside the app's own executable. The core starts it, so the shell
/// plugin does not take part.
pub(crate) fn transcription_helper() -> Result<std::path::PathBuf, String> {
    let app = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(app.with_file_name(format!("mojiroku-stt{}", std::env::consts::EXE_SUFFIX)))
}

#[derive(serde::Serialize)]
pub(crate) struct TranscriptionModelChoice {
    file: String,
    engine: mojiroku_core::models::TranscriptionEngine,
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
                engine: model.engine,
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
        downloaded: mojiroku_core::models::summary_model_downloaded(c, &models_dir),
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

/// Queue transcription of an audio file (ADR-0024).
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

    // Copy the original under recordings by ID and extension.
    copy_recording_original(&app, &id, &path).await?;

    // Start at zero duration and fill it on completion.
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

/// Return the saved summary and row ID so undo removes only this version.
#[derive(serde::Serialize)]
pub(crate) struct SavedSummary {
    #[serde(flatten)]
    summary: mojiroku_core::Summary,
    summary_id: i64,
    /// False also when the version before went because it was made before a passage was removed (ADR-0095).
    undo: bool,
}

impl SavedSummary {
    fn new(store: &SqliteStore, (summary_id, summary): (i64, mojiroku_core::Summary)) -> Self {
        Self {
            undo: store.has_earlier_summary(summary_id).unwrap_or(true),
            summary,
            summary_id,
        }
    }
}

/// Generate a summary or minutes from a transcript.
///
/// Allow cancellation during regeneration. `automatic` is for minutes that nobody clicked for: see
/// [`may_run_unasked`].
#[tauri::command]
pub(crate) async fn summarize(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    cancels: State<'_, SummarizeCancels>,
    transcript: mojiroku_core::Transcript,
    recording_id: String,
    template_id: String,
    automatic: Option<bool>,
) -> Result<SavedSummary, String> {
    let ticket = cancels.0.begin(&recording_id);
    let sidecar_running = std::sync::atomic::AtomicBool::new(false);
    let stop = SidecarStop {
        ticket: &ticket,
        running: &sidecar_running,
    };
    let automatic = automatic.unwrap_or(false);
    let stop_all = || cancels.0.cancel(&recording_id);
    let work = summarize_until_saved(
        &app,
        &store,
        &stop,
        transcript,
        recording_id.clone(),
        template_id,
        automatic,
    );
    let run = until_cancelled(&stop, SUMMARIZE_CANCELLED, work);
    if !automatic {
        return run.await;
    }
    tokio::pin!(run);
    let mut poll = tokio::time::interval(std::time::Duration::from_millis(100));
    let mut gave_way = false;
    loop {
        tokio::select! {
            result = &mut run => return match result {
                Err(e) if gave_way && e == SUMMARIZE_CANCELLED => Err(SUMMARIZE_GAVE_WAY.into()),
                other => other,
            },
            // Other heavy work or a dictation waits (ADR-0089).
            _ = poll.tick(), if !gave_way => {
                let runs = sidecar_running.load(std::sync::atomic::Ordering::SeqCst);
                gave_way = runs && anything_waits() && !ticket.is_cancelled() && stop_all();
            }
        }
    }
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
                // `work` is safe: it is waiting for the permit, for the end of the live translator
                // (`acquire_heavy_job_for` keeps the permit until then) or for a download. A download in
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

/// Cancellation result. Show no error in the UI.
pub(crate) const SUMMARIZE_CANCELLED: &str = "summarize.cancelled";
/// Automatic minutes made room for other work. The window starts them again.
const SUMMARIZE_GAVE_WAY: &str = "summarize.gave_way";

/// Per-recording cancellation flags (Issue #223).
#[derive(Default)]
pub(crate) struct SummarizeCancels(pub(crate) mojiroku_core::cancel::Registry);

/// Cancel running minutes or summary generation if present.
#[tauri::command]
pub(crate) fn cancel_summarize(cancels: State<'_, SummarizeCancels>, recording_id: String) -> bool {
    cancels.0.cancel(&recording_id)
}

/// Save a summary corrected by hand as a new version (Issue #590). `before` is the text the user
/// started from. Refused while a summary of the recording is made, which would replace the edit.
#[tauri::command]
pub(crate) fn edit_summary(
    store: State<'_, SqliteStore>,
    cancels: State<'_, SummarizeCancels>,
    recording_id: String,
    template_id: String,
    before: String,
    content: String,
) -> Result<SavedSummary, String> {
    if cancels.0.is_running(&recording_id) {
        return Err("error.summary.busy".to_string());
    }
    let saved = store
        .edit_summary(&recording_id, &template_id, &before, &content)
        .map_err(core_err)?;
    Ok(SavedSummary::new(&store, saved))
}

/// Undo regeneration by removing the latest version (Issue #223).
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

/// Toggle completion for a minutes action item (Issue #337).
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

/// Open items across recordings from the latest version of each template.
#[tauri::command]
pub(crate) fn list_open_action_items(
    store: State<'_, SqliteStore>,
) -> Result<Vec<mojiroku_core::store::OpenActionItem>, String> {
    store.list_open_action_items().map_err(core_err)
}

/// Decisions and open items in this recording's series.
#[tauri::command]
pub(crate) fn series_digest(
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<Option<mojiroku_core::store::SeriesDigest>, String> {
    store.series_digest(&recording_id).map_err(core_err)
}

/// The `idx` of the transcript line that a decision or a to-do of this recording comes from.
#[tauri::command]
pub(crate) fn source_line(
    store: State<'_, SqliteStore>,
    recording_id: String,
    item: String,
) -> Result<Option<u32>, String> {
    store.source_line(&recording_id, &item).map_err(core_err)
}

/// Whether minutes may be made without a click: only when the user switched it on, and with the AI on
/// this computer whose model is on the disk, so that nothing is sent or downloaded (ADR-0089).
fn may_run_unasked(cfg: &settings::Settings, model_downloaded: bool) -> bool {
    cfg.auto_minutes && cfg.engine != "cloud" && model_downloaded
}

/// Ends minutes that nobody clicked for when they may not run, or not any more.
fn check_unasked(app: &AppHandle, cfg: &settings::Settings) -> Result<(), String> {
    let models_dir = resolve_models_dir(app)?;
    // The same choice as in `run_summary_model`.
    let model = mojiroku_core::models::select_summary_model_with(
        cfg.requested_local_summary_model(),
        mojiroku_core::hardware::total_memory_bytes(),
        &models_dir,
    );
    let downloaded = mojiroku_core::models::summary_model_downloaded(model, &models_dir);
    if may_run_unasked(cfg, downloaded) {
        Ok(())
    } else {
        Err(SUMMARIZE_CANCELLED.to_string())
    }
}

async fn summarize_until_saved(
    app: &AppHandle,
    store: &SqliteStore,
    stop: &SidecarStop<'_>,
    transcript: mojiroku_core::Transcript,
    recording_id: String,
    template_id: String,
    automatic: bool,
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
    // Read the summary engine preference and route BYOK requests to the cloud.
    let cfg = load_settings(&app)?;
    // The window checked this too, but the settings can have changed since. The rest uses this `cfg`.
    if automatic {
        check_unasked(&app, &cfg)?;
    }
    // Choose the output language for template instructions and prompts.
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());
    // Resolved once, before any download or provider call, so a template edited meanwhile
    // cannot mix two texts and an unknown id never becomes the minutes (Issue #318).
    let template =
        mojiroku_core::summarize::load_template(&resolve_app_data_dir(&app)?, &template_id, lang)
            .map_err(core_err)?;
    let stored = store
        .get_recording_detail(&recording_id)
        .map_err(core_err)?;
    // The window sent lines that were removed while it did (ADR-0095). A removal that begins later is refused.
    if stored
        .as_ref()
        .is_some_and(|d| d.transcript.segments.len() < transcript.segments.len())
    {
        return Err("error.segment.changed".to_string());
    }
    let speakers = stored.map_or_else(Vec::new, |detail| detail.speakers);
    if cfg.engine == "cloud" {
        let summary =
            summarize_cloud(&app, Some(&recording_id), transcript, template, &cfg).await?;
        not_cancelled()?;
        // The cloud AI gets no names. They are put into its answer here (ADR-0082).
        let summary = mojiroku_core::summarize::names::name_cloud_answer(summary, &speakers, lang);
        let saved = store
            .save_summary_for_transcript(&recording_id, &summary, &source, &speakers)
            .map_err(|e| e.to_string())?;
        return Ok(SavedSummary::new(store, saved));
    }

    let (in_prompt, named_later) =
        mojiroku_core::summarize::names::names_for_prompt(&speakers, lang);
    let prompt =
        mojiroku_core::summarize::build_prompt_with_names(&transcript, &in_prompt, &template, lang);
    let run = SummaryModelRun {
        recording_id: &recording_id,
        event: "summarize://progress",
        stage: "summarize",
        prompt,
        lang,
        max_tokens: None,
        unasked: automatic,
    };
    let (stdout, omitted) = run_summary_model(&app, &cfg, run, stop).await?;
    let mut content = mojiroku_core::summarize::tidy_local_output(&stdout);
    // Say which part of a long recording the summary leaves out (Issue #399). The note is
    // part of the text, so the screen, exports and MCP show it as they are.
    let omitted = omitted.and_then(|(start, end)| {
        mojiroku_core::summarize::omitted_lines(&source, &in_prompt, &template, lang, start, end)
    });
    if let Some(lines) = &omitted {
        let range = mojiroku_core::summarize::omitted_time_range(&source, lines);
        content = mojiroku_core::summarize::with_omission_note(&content, range, lang);
    }
    // The minutes' to-dos also become action items (Issue #222).
    let starts = mojiroku_core::summarize::line_starts(&source, omitted);
    let summary = mojiroku_core::summarize::finish_summary(&template, content, &starts);
    let summary = mojiroku_core::summarize::names::owners_as_given(summary, &in_prompt, lang);
    let summary = mojiroku_core::summarize::names::put_names_in(summary, &named_later);
    // Append a summary to this recording synchronously.
    not_cancelled()?;
    // As stored: with the done state that a redo carried over (#337) and the names given meanwhile.
    let saved = store
        .save_summary_for_transcript(&recording_id, &summary, &source, &speakers)
        .map_err(|e| e.to_string())?;
    Ok(SavedSummary::new(store, saved))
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
    /// Nobody clicked for it, so it gives way to other work (ADR-0089).
    pub(crate) unasked: bool,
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

    // Serialize the local summary sidecar with other heavy jobs.
    let _heavy_permit = acquire_heavy_job_for(app, run.event, Some(run.recording_id)).await;
    // Dropped before the permit.
    let _gives_way = run.unasked.then(gives_way);
    if run.unasked {
        // The user can have switched it off during the wait.
        check_unasked(app, &load_settings(app)?)?;
    }

    // 1. Download the LLM if missing. This can block.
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
    let max_context = mojiroku_core::models::max_summary_context(
        mojiroku_core::hardware::total_memory_bytes(),
        // The graphics card of a PC can be too small, and then the processor does the work.
        cfg!(target_os = "macos"),
    );
    let (stdout, stderr) = run_local_llm_output(
        app,
        &model_path,
        &run.prompt,
        run.lang,
        (run.max_tokens, max_context),
        Some(stop),
    )
    .await?;
    drop(model_reservation);
    Ok((stdout, omitted_bytes(&stderr)))
}

/// Limit sidecar output tokens for titles.
pub(crate) const TITLE_MAX_TOKENS: u32 = 48;

/// Find the preferred local summary model without downloading.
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

/// Generate a title at the user's request from the detail view (Issue #4).
///
/// An explicit request can replace a custom title. Automatic title jobs only replace defaults.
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
    let lines = transcript.segments.len();
    if lines == 0 {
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
    // Preserve renames made elsewhere during generation.
    let current_title = store
        .get_recording_detail(&recording_id)
        .map_err(|e| e.to_string())?
        .and_then(|d| d.recording.title);
    if current_title != original_title {
        return Err("error.title.changed".to_string());
    }
    let saved = store
        .save_made_title(&recording_id, &title, original_title.as_deref(), lines)
        .map_err(|e| e.to_string())?;
    match saved {
        true => Ok(title),
        // Lines were removed meanwhile (ADR-0095).
        false => Err("error.segment.changed".to_string()),
    }
}

/// Limit each local summary or title run so a stalled sidecar cannot hold HEAVY_ML_JOB forever.
/// Allow long meetings with up to 65,536 context tokens and 2,048 output tokens by default.
const LOCAL_LLM_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Detail key for sidecar timeout errors.
const LOCAL_LLM_TIMEOUT_DETAIL: &str = "error.summarize.timeout";

/// Sidecar exit status and captured output.
struct SidecarOutput {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Append one line from a shell plugin event.
fn push_line(buf: &mut Vec<u8>, line: &[u8]) {
    buf.extend_from_slice(line);
    if !matches!(line.last(), Some(b'\n' | b'\r')) {
        buf.push(b'\n');
    }
}

/// Collect output like Command::output. On timeout, stop the child and wait for Terminated
/// before returning so the caller retains the heavy job permit until the process exits.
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
                // The channel closes after all output and termination events arrive.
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

/// Run the local mojiroku-llm sidecar for a title. A title does not need the middle of a long meeting, and
/// the captions of the next recording wait for it.
pub(crate) async fn run_local_llm(
    app: &AppHandle,
    model_path: &std::path::Path,
    prompt: &str,
    lang: mojiroku_core::lang::Lang,
    max_tokens: Option<u32>,
    stop: Option<&SidecarStop<'_>>,
) -> Result<String, String> {
    let max_context = mojiroku_core::models::SHORT_SUMMARY_CONTEXT;
    run_local_llm_output(
        app,
        model_path,
        prompt,
        lang,
        (max_tokens, max_context),
        stop,
    )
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

/// Run the sidecar and return its stdout and stderr. `max_tokens` limits what it writes, and
/// `max_context` what it reads and writes together.
async fn run_local_llm_output(
    app: &AppHandle,
    model_path: &std::path::Path,
    prompt: &str,
    lang: mojiroku_core::lang::Lang,
    (max_tokens, max_context): (Option<u32>, u32),
    stop: Option<&SidecarStop<'_>>,
) -> Result<(String, String), String> {
    use tauri_plugin_shell::ShellExt;

    // Pass prompts in a temporary file to avoid argument limits for long transcripts.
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
    // Pass --no-think for reasoning models such as Qwen3.
    //
    // Use SummaryModel::thinking. The flag adds prompt tags and changes output even on Qwen2.5.
    if mojiroku_core::models::needs_no_think(
        &model_path.file_name().unwrap_or_default().to_string_lossy(),
    ) {
        args.push("--no-think".to_string());
    }
    args.push("--max-context".to_string());
    args.push(max_context.to_string());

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

/// Keep cloud summary API keys in Rust and read them from Keychain.
async fn summarize_cloud(
    app: &AppHandle,
    recording_id: Option<&str>,
    transcript: mojiroku_core::Transcript,
    template: mojiroku_core::SummaryTemplate,
    cfg: &settings::Settings,
) -> Result<mojiroku_core::Summary, String> {
    use mojiroku_core::summarize::{AnthropicSummarizer, OpenAiSummarizer, SummarizeProvider};

    let model = cfg.effective_model(); // Resolve defaults before sending to avoid empty values
    let provider = cfg.provider.clone();
    let key_name = secrets::byok_key_name(&provider);
    // Choose output language for instructions and the system prompt.
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());

    emit_progress_for(
        app,
        "summarize://progress",
        recording_id,
        "summarize",
        0,
        None,
    );

    // Keychain dialogs and ureq can block.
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
    #[cfg(unix)]
    use tauri_plugin_shell::ShellExt;

    #[cfg(unix)]
    fn test_app() -> tauri::App<tauri::test::MockRuntime> {
        tauri::test::mock_builder()
            .plugin(tauri_plugin_shell::init())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap()
    }

    /// ADR-0089: nothing is sent or downloaded for minutes that nobody clicked for.
    #[test]
    fn minutes_run_unasked_only_with_a_downloaded_local_model() {
        let may = |auto_minutes: bool, engine: &str, downloaded: bool| {
            let cfg = settings::Settings {
                auto_minutes,
                engine: engine.into(),
                ..Default::default()
            };
            may_run_unasked(&cfg, downloaded)
        };
        assert!(may(true, "local", true));
        assert!(!may(true, "local", false));
        assert!(!may(true, "cloud", true));
        assert!(!may(false, "local", true));
    }

    /// Preserve incoming newlines and handle a final line without one.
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

    /// Verify bounded execution preserves output and exit status.
    #[cfg(unix)]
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
    #[cfg(unix)]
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
