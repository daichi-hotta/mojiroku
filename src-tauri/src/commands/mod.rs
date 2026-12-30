//! Tauri commands registered in lib.rs by run().
//!
//! Move heavy work to spawn_blocking.

pub mod ask;
pub mod audio_storage;
pub mod backup;
pub mod export;
pub mod history;
pub mod jobs;
pub mod mcp;
pub mod minutes_folder;
pub mod passage;
pub mod recording;
pub mod settings;
pub mod speaker;
pub mod templates;
pub mod transcription;

use crate::secrets;
use mojiroku_core::store::SqliteStore;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tauri::{AppHandle, Emitter, Manager};

/// Payload for transcription progress events.
#[derive(Clone, serde::Serialize)]
struct Progress {
    stage: String,
    done: u64,
    total: Option<u64>,
    /// Recording ID for summary progress.
    #[serde(skip_serializing_if = "Option::is_none")]
    recording_id: Option<String>,
}

/// Shared response for stopping capture, importing and enqueueing jobs.
#[derive(Clone, serde::Serialize)]
pub(crate) struct StartJobResult {
    pub recording_id: String,
    /// Queued job ID, absent for audio-only saves (ADR-0024).
    pub job_id: Option<String>,
    /// Why the note of the user was not saved with the recording (Issue #644).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_error: Option<String>,
}

/// Background job update (job://update).
#[derive(Clone, serde::Serialize)]
pub(crate) struct JobUpdate {
    pub job_id: String,
    pub recording_id: String,
    pub kind: String,
    /// "pending" | "running" | "done" | "failed" | "canceled".
    pub status: String,
    /// Current processing stage.
    pub stage: Option<String>,
    pub done: u64,
    pub total: Option<u64>,
    /// Error key for translateError.
    pub error: Option<String>,
}

/// Emit job://update.
pub(crate) fn emit_job_update(app: &AppHandle, update: &JobUpdate) {
    let _ = app.emit("job://update", update);
}

// Serialize heavy ML jobs

/// Share one permit across Whisper, diarization and local summaries.
///
/// Concurrent Metal and ONNX workloads can exhaust memory on 16 GB machines.
static HEAVY_ML_JOB: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// The permit only if nobody has it or waits for it.
pub(crate) fn try_acquire_heavy_job() -> Option<tokio::sync::SemaphorePermit<'static>> {
    HEAVY_ML_JOB.try_acquire().ok()
}

/// The turn of the live captions, or `None` once `stop` is set. Waiters get the permit in the order
/// in which they came, so the translations of captions, one right after the other, cannot keep the
/// captions out. Blocks the thread.
pub(crate) fn wait_for_live_job(
    stop: &AtomicBool,
) -> Option<tokio::sync::SemaphorePermit<'static>> {
    tauri::async_runtime::block_on(async {
        let turn = acquire_heavy_job_permit();
        tokio::pin!(turn);
        while !stop.load(Ordering::Relaxed) {
            tokio::select! {
                permit = &mut turn => return Some(permit),
                _ = tokio::time::sleep(std::time::Duration::from_millis(80)) => {}
            }
        }
        None
    })
}

pub(crate) fn heavy_job_busy() -> bool {
    HEAVY_ML_JOB.available_permits() == 0
}

/// Return a permit that releases on drop.
pub(crate) async fn acquire_heavy_job(
    app: &AppHandle,
    event: &str,
) -> tokio::sync::SemaphorePermit<'static> {
    acquire_heavy_job_for(app, event, None).await
}

/// Include recording_id in queued summary notifications.
pub(crate) async fn acquire_heavy_job_for(
    app: &AppHandle,
    event: &str,
    recording_id: Option<&str>,
) -> tokio::sync::SemaphorePermit<'static> {
    if heavy_job_busy() {
        emit_progress_for(app, event, recording_id, "queued", 0, None);
    }
    let permit = acquire_counted(&HEAVY_ML_JOB, &HEAVY_JOB_WAITERS).await;
    let app = app.clone();
    keep_during(permit, async move {
        crate::live_translation::unload(&app).await;
    })
    .await
}

/// `permit` after `work`. A caller that stops waiting ends neither: Stop must not let the next job load
/// its model beside a translator that has not exited yet.
async fn keep_during<P: Send + 'static>(
    permit: P,
    work: impl std::future::Future<Output = ()> + Send + 'static,
) -> P {
    let task = tauri::async_runtime::spawn(async move {
        work.await;
        permit
    });
    task.await.expect("unloading the translator does not panic")
}

/// Track acquire_heavy_job_for callers because the semaphore hides waiters.
static HEAVY_JOB_WAITERS: AtomicUsize = AtomicUsize::new(0);

/// Background transcript translation yields to these callers, excluding the job queue's own permit
/// requests (Issue #40).
pub(crate) fn heavy_job_waits() -> bool {
    HEAVY_JOB_WAITERS.load(Ordering::SeqCst) > 0
}

/// Callers of `acquire_heavy_job_permit`: jobs of the queue and live captions.
static OTHER_WAITERS: AtomicUsize = AtomicUsize::new(0);

/// Automatic minutes give way to everything that waits for the permit (ADR-0089). A translation of a
/// transcript never waits for it.
pub(crate) fn anything_waits() -> bool {
    heavy_job_waits() || OTHER_WAITERS.load(Ordering::SeqCst) > 0
}

/// Counts one waiter in its counter until it is dropped.
pub(crate) struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn new(waiters: &'a AtomicUsize) -> Self {
        waiters.fetch_add(1, Ordering::SeqCst);
        Self(waiters)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Count until acquisition or cancellation of the future.
async fn acquire_counted(
    semaphore: &'static tokio::sync::Semaphore,
    waiters: &AtomicUsize,
) -> tokio::sync::SemaphorePermit<'static> {
    let _waiting = Waiting::new(waiters);
    semaphore
        .acquire()
        .await
        .expect("HEAVY_ML_JOB semaphore は close しない")
}

/// Set while a transcript translation, automatic minutes or the first run of a model hold `HEAVY_ML_JOB`. Only
/// such a holder gives way to a dictation (ADR-0062, ADR-0089, ADR-0084, Issue #458).
static HOLDER_GIVES_WAY: AtomicBool = AtomicBool::new(false);

/// Tells dictation that the holder of the permit gives way, until it is dropped. Drop it before the
/// permit.
pub(crate) struct GivesWay(());

pub(crate) fn gives_way() -> GivesWay {
    HOLDER_GIVES_WAY.store(true, Ordering::SeqCst);
    GivesWay(())
}

impl Drop for GivesWay {
    fn drop(&mut self) {
        HOLDER_GIVES_WAY.store(false, Ordering::SeqCst);
    }
}

/// The permit of a dictation, or its wait for a translation that gives way.
pub(crate) enum DictationTurn {
    /// Never read: dropping it gives the permit back.
    Held(#[allow(dead_code)] tokio::sync::SemaphorePermit<'static>),
    /// Counted only in `wait`, so that a shortcut or a short press does not stop the translation.
    Waiting {
        semaphore: &'static tokio::sync::Semaphore,
        waiters: &'static AtomicUsize,
        translation: &'static AtomicBool,
    },
}

/// How often a waiting dictation looks whether a translation still holds the permit.
const LOOK_AT_HOLDER: std::time::Duration = std::time::Duration::from_millis(50);

/// The permit at once, the wait when a translation holds it, or `None` when other work does.
pub(crate) fn claim_for_dictation() -> Option<DictationTurn> {
    claim(&HEAVY_ML_JOB, &HEAVY_JOB_WAITERS, &HOLDER_GIVES_WAY)
}

fn claim(
    semaphore: &'static tokio::sync::Semaphore,
    waiters: &'static AtomicUsize,
    translation: &'static AtomicBool,
) -> Option<DictationTurn> {
    if let Ok(permit) = semaphore.try_acquire() {
        return Some(DictationTurn::Held(permit));
    }
    if !translation.load(Ordering::SeqCst) {
        // The holder may have let go in between.
        return semaphore.try_acquire().ok().map(DictationTurn::Held);
    }
    Some(DictationTurn::Waiting {
        semaphore,
        waiters,
        translation,
    })
}

impl DictationTurn {
    /// Blocks the thread until the permit comes, at most `limit`, and counts in `HEAVY_JOB_WAITERS`
    /// meanwhile, so that the translation stops. Ends early once no translation holds the permit
    /// and it did not come, because other work does not give way. Whether it has the permit.
    pub(crate) fn wait(&mut self, limit: std::time::Duration) -> bool {
        let Self::Waiting {
            semaphore,
            waiters,
            translation,
        } = self
        else {
            return true;
        };
        let (semaphore, waiters, translation) = (*semaphore, *waiters, *translation);
        // The timer needs the runtime, so it is made inside.
        let acquired = tauri::async_runtime::block_on(async {
            let _counted = Waiting::new(waiters);
            let deadline = tokio::time::Instant::now() + limit;
            let acquire = semaphore.acquire();
            tokio::pin!(acquire);
            // The translation clears its flag just before it lets go, so the permit gets one more
            // look to arrive.
            let mut other_holder = false;
            loop {
                let look = (tokio::time::Instant::now() + LOOK_AT_HOLDER).min(deadline);
                tokio::select! {
                    permit = &mut acquire => return Some(permit),
                    _ = tokio::time::sleep_until(look) => {}
                }
                let holds = translation.load(Ordering::SeqCst);
                if look >= deadline || (!holds && other_holder) {
                    return None;
                }
                other_holder = !holds;
            }
        });
        match acquired {
            Some(permit) => {
                *self = Self::Held(permit.expect("HEAVY_ML_JOB semaphore は close しない"));
                true
            }
            None => false,
        }
    }
}

/// Acquire silently for background workers that emit their own updates. Work that loads a model of
/// its own calls `live_translation::unload` next, as `acquire_heavy_job_for` does.
pub(crate) async fn acquire_heavy_job_permit() -> tokio::sync::SemaphorePermit<'static> {
    acquire_counted(&HEAVY_ML_JOB, &OTHER_WAITERS).await
}

// Shared command helpers

/// Convert core errors to frontend strings.
///
/// Pass localized error keys through without Display prefixes.
///
/// Keep the match arms in sync with variants that return keys.
pub(crate) fn core_err(e: mojiroku_core::CoreError) -> String {
    use mojiroku_core::CoreError;
    match e {
        CoreError::Cancelled => crate::jobs::JOB_CANCELED.to_string(),
        CoreError::Model(m) | CoreError::Calendar(m) | CoreError::Db(m) | CoreError::Io(m)
            if m.starts_with("error.") =>
        {
            m
        }
        other => other.to_string(),
    }
}

/// Resolve the app data directory. After a failed move it is not the one Tauri names (ADR-0079).
pub(crate) fn resolve_app_data_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    match app.try_state::<crate::data_folder::DataFolder>() {
        Some(data) => Ok(data.path.clone()),
        None => app.path().app_data_dir().map_err(|e| e.to_string()),
    }
}

/// Resolve app_data_dir/models. The app from the Microsoft Store keeps them in its app data, which
/// Windows deletes with the app: they have several GB and can be downloaded again (ADR-0087).
pub(crate) fn resolve_models_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    #[cfg(windows)]
    if mojiroku_core::msix::is_packaged() {
        let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
        return Ok(std::path::PathBuf::from(local)
            .join(&app.config().identifier)
            .join("models"));
    }
    resolve_app_data_dir(app).map(|d| d.join("models"))
}

/// Resolve app_data_dir/recordings for original audio.
pub(crate) fn resolve_recordings_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    resolve_app_data_dir(app).map(|d| d.join("recordings"))
}

/// Read settings from the app data directory.
pub(crate) fn load_settings(app: &AppHandle) -> Result<crate::settings::Settings, String> {
    Ok(crate::settings::load(&resolve_app_data_dir(app)?))
}

/// Load owned recording details by ID.
pub(crate) fn resolve_recording_detail(
    store: &SqliteStore,
    id: &str,
) -> Result<mojiroku_core::store::RecordingDetail, String> {
    store
        .get_recording_detail(id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "error.recording.not_found".to_string())
}

/// Trim titles and fall back to the default if empty or taken from an event without a title.
pub(crate) fn resolve_recording_title(title: Option<String>, default: &str) -> String {
    title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty() && t != mojiroku_core::calendar::UNTITLED)
        .unwrap_or_else(|| default.to_string())
}

/// Require a nonblank Keychain secret.
pub(crate) fn get_secret_or_error(name: &str, missing_msg: &str) -> Result<String, String> {
    secrets::get(name)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| missing_msg.to_string())
}

/// Emit progress.
pub(crate) fn emit_progress(
    app: &AppHandle,
    event: &str,
    stage: &str,
    done: u64,
    total: Option<u64>,
) {
    emit_progress_for(app, event, None, stage, done, total);
}

/// Attach the recording ID to progress events.
pub(crate) fn emit_progress_for(
    app: &AppHandle,
    event: &str,
    recording_id: Option<&str>,
    stage: &str,
    done: u64,
    total: Option<u64>,
) {
    let _ = app.emit(
        event,
        Progress {
            stage: stage.to_string(),
            done,
            total,
            recording_id: recording_id.map(str::to_owned),
        },
    );
}

/// Insert a recording before transcription and honor audio-only mode.
pub(crate) fn insert_recording_and_maybe_enqueue(
    app: &AppHandle,
    store: &SqliteStore,
    queue: &crate::jobs::JobQueue,
    recording: &mojiroku_core::Recording,
    diarize: bool,
    record_only: bool,
    // Meeting recordings only (Issue #65): mic-vs-system start offset. Written before the
    // job is enqueued because the worker may pick the job up immediately.
    mic_offset_ms: Option<i64>,
) -> Result<StartJobResult, String> {
    insert_recording_and_maybe_enqueue_with_live_history(
        app,
        store,
        queue,
        recording,
        diarize,
        record_only,
        mic_offset_ms,
        &[],
        &[],
        &[],
        &[],
        "",
    )
}

/// Meetings also save their live translations and live transcript in the same
/// transaction as the recording row (ADR-0038, ADR-0048), and their language switches
/// before the job is queued (Issue #365). Participants are saved before the job too (#489).
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert_recording_and_maybe_enqueue_with_live_history(
    app: &AppHandle,
    store: &SqliteStore,
    queue: &crate::jobs::JobQueue,
    recording: &mojiroku_core::Recording,
    diarize: bool,
    record_only: bool,
    mic_offset_ms: Option<i64>,
    translations: &[mojiroku_core::store::SavedLiveTranslation],
    captions: &[mojiroku_core::store::SavedLiveCaption],
    switches: &[mojiroku_core::LanguageSwitch],
    participants: &[String],
    note: &str,
) -> Result<StartJobResult, String> {
    // Snapshot language and diarization when enqueueing.
    let params = if record_only {
        None
    } else {
        Some(jobs::snapshot_params(app, diarize)?)
    };
    let (job_id, note_error) = save_recording_and_maybe_enqueue(
        store,
        recording,
        params.as_ref(),
        mic_offset_ms,
        translations,
        captions,
        switches,
        participants,
        note,
    )?;
    // Also without a job: the worker then makes the tracks smaller (ADR-0090).
    queue.wake();
    Ok(StartJobResult {
        recording_id: recording.id.clone(),
        job_id,
        note_error,
    })
}

/// Store side of [`insert_recording_and_maybe_enqueue_with_live_history`]: saves the row,
/// live history and start offset, then queues a transcription job only when `params` is
/// given (None saves audio only). Returns the job ID and why the note was not saved. Kept apart from the AppHandle
/// so it can be tested against an in-memory store.
#[allow(clippy::too_many_arguments)]
pub(crate) fn save_recording_and_maybe_enqueue(
    store: &SqliteStore,
    recording: &mojiroku_core::Recording,
    params: Option<&mojiroku_core::store::JobParams>,
    mic_offset_ms: Option<i64>,
    translations: &[mojiroku_core::store::SavedLiveTranslation],
    captions: &[mojiroku_core::store::SavedLiveCaption],
    switches: &[mojiroku_core::LanguageSwitch],
    participants: &[String],
    note: &str,
) -> Result<(Option<String>, Option<String>), String> {
    store
        .insert_recording_with_live_history(recording, translations, captions)
        .map_err(|e| e.to_string())?;
    if let Some(offset) = mic_offset_ms {
        store
            .set_mic_offset_ms(&recording.id, offset)
            .map_err(|e| e.to_string())?;
    }
    // Without them the job uses the snapshot language; the recording is kept either way.
    if let Err(e) = store.set_language_switches(&recording.id, switches) {
        eprintln!("language switches not saved (recording is saved): {e}");
    }
    // A bad list never makes Stop fail (Issue #489). The names are not logged.
    if let Err(e) = store.set_participants(&recording.id, participants) {
        eprintln!(
            "participants not saved (recording is saved): {}",
            core_err(e)
        );
    }
    // Here, so that quitting during Stop does not lose it. The app keeps a note that was not saved.
    let note_error = match note.trim() {
        "" => None,
        _ => store.set_note(&recording.id, note).map_err(core_err).err(),
    };
    let Some(params) = params else {
        return Ok((None, note_error));
    };
    let jid = uuid::Uuid::new_v4().to_string();
    store
        .enqueue_job(&jid, &recording.id, "transcribe", params)
        .map_err(|e| e.to_string())?;
    Ok((Some(jid), note_error))
}

/// Forward background progress to job://update.
///
/// Write jobs.stage only on stage changes.
pub(crate) fn job_progress_callback(
    app: AppHandle,
    job_id: String,
    recording_id: String,
    kind: String,
) -> impl Fn(&str, u64, Option<u64>) {
    let last_stage: std::cell::RefCell<Option<String>> = std::cell::RefCell::new(None);
    move |stage: &str, done: u64, total: Option<u64>| {
        let changed = last_stage.borrow().as_deref() != Some(stage);
        if changed {
            *last_stage.borrow_mut() = Some(stage.to_string());
            let store = app.state::<SqliteStore>();
            if let Err(e) = store.set_job_stage(&job_id, stage) {
                eprintln!("[jobs] set_job_stage 失敗（進捗表示のみ・処理は続行）: {e}");
            }
        }
        emit_job_update(
            &app,
            &JobUpdate {
                job_id: job_id.clone(),
                recording_id: recording_id.clone(),
                kind: kind.clone(),
                status: "running".to_string(),
                stage: Some(stage.to_string()),
                done,
                total,
                error: None,
            },
        );
    }
}

/// Accepted import extensions, case insensitive.
/// With VIDEO_EXTENSIONS the same as IMPORT_EXT in HomeView.tsx. Only allow formats enabled in Symphonia.
const AUDIO_EXTENSIONS: &[&str] = &["mp3", "wav", "m4a", "aac", "aiff", "flac", "ogg"];
/// Only their sound is kept (ADR-0097).
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "mov"];

fn has_extension(path: &std::path::Path, known: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| known.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Check for a regular file with a supported extension.
/// Follow symlinks but reject directories, devices and FIFOs. Copying a FIFO would block.
fn check_import_source(path: &std::path::Path) -> Result<(), String> {
    if !has_extension(path, AUDIO_EXTENSIONS) && !has_extension(path, VIDEO_EXTENSIONS) {
        return Err("error.recording.unsupported_file".into());
    }
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err("error.recording.not_a_file".into()),
        Err(e) => Err(format!("error.recording.copy_failed: {e}")),
    }
}

/// Copy imported originals under the recording ID, but only the sound of a video.
/// Workers read this copy. If it fails, create neither a recording nor a job (ADR-0023/0024).
/// Validate just before copying and run the copy off the async executor.
pub(crate) async fn copy_recording_original(
    app: &AppHandle,
    id: &str,
    src_path: &str,
) -> Result<(), String> {
    let rec_dir = resolve_recordings_dir(app)?;
    let (src, id) = (std::path::PathBuf::from(src_path), id.to_string());
    tauri::async_runtime::spawn_blocking(move || copy_import(&src, &rec_dir, &id))
        .await
        .map_err(|e| e.to_string())?
}

fn copy_import(src: &std::path::Path, rec_dir: &std::path::Path, id: &str) -> Result<(), String> {
    check_import_source(src)?;
    let failed = |e: &dyn std::fmt::Display| format!("error.recording.copy_failed: {e}");
    std::fs::create_dir_all(rec_dir).map_err(|e| failed(&e))?;
    if has_extension(src, VIDEO_EXTENSIONS) {
        return match mojiroku_core::audio::video::keep_sound(src, &rec_dir.join(id)) {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err("error.recording.no_sound".into()),
            Err(mojiroku_core::error::CoreError::Audio(e)) => {
                Err(format!("error.recording.video_broken: {e}"))
            }
            Err(e) => Err(failed(&e)),
        };
    }
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("bin");
    std::fs::copy(src, rec_dir.join(format!("{id}.{ext}")))
        .map(|_| ())
        .map_err(|e| failed(&e))
}

/// Write interleaved f32 PCM as 16-bit WAV.
#[cfg(test)]
pub(crate) fn write_wav(
    path: &std::path::Path,
    samples: &[f32],
    sample_rate: u32,
    channels: u16,
) -> Result<(), String> {
    let mut writer = crate::audio::spool::WavSpoolWriter::create(path, sample_rate, channels)?;
    writer.append(samples)?;
    writer.finalize().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mojiroku_core::store::{CaptionTrack, JobParams, SavedLiveCaption, SavedLiveTranslation};

    #[tokio::test]
    async fn a_stop_keeps_the_permit_until_the_translator_has_ended() {
        static PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let (ended, translator) = tokio::sync::oneshot::channel::<()>();
        let turn = keep_during(PERMITS.acquire().await.unwrap(), async {
            translator.await.unwrap();
        });
        let soon = std::time::Duration::from_millis(50);
        // The timeout drops the turn, as a stop does.
        assert!(tokio::time::timeout(soon, turn).await.is_err());
        assert!(PERMITS.try_acquire().is_err());
        ended.send(()).unwrap();
        let next = tokio::time::timeout(std::time::Duration::from_secs(3), PERMITS.acquire());
        assert!(next.await.is_ok());
    }

    #[test]
    fn only_a_real_title_replaces_the_default() {
        for (title, want) in [
            (Some(" 定例 "), "定例"),
            (Some(" "), "録音"),
            (Some("(無題)"), "録音"),
            (None, "録音"),
        ] {
            assert_eq!(resolve_recording_title(title.map(Into::into), "録音"), want);
        }
    }

    fn meeting_row(id: &str) -> mojiroku_core::Recording {
        mojiroku_core::Recording {
            id: id.into(),
            source_type: mojiroku_core::SourceType::Live,
            title: Some("会議".into()),
            duration_ms: 60_000,
            sample_rate: 48_000,
            created_at: "2026-12-19T00:00:00Z".into(),
        }
    }

    fn live_history() -> (Vec<SavedLiveTranslation>, Vec<SavedLiveCaption>) {
        (
            vec![SavedLiveTranslation {
                source_id: 0,
                source_text: "こんにちは".into(),
                target: "en".into(),
                translation: "Hello".into(),
            }],
            vec![SavedLiveCaption {
                caption_id: 0,
                text: "こんにちは".into(),
                committed: true,
                track: Some(CaptionTrack::System),
                start_ms: Some(0),
                end_ms: Some(1200),
            }],
        )
    }

    /// Count waiters until acquisition or cancellation.
    #[tokio::test]
    async fn waiters_are_counted_until_permit_or_drop() {
        static SEMAPHORE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let waiters = AtomicUsize::new(0);
        let held = SEMAPHORE.try_acquire().unwrap();
        let short = std::time::Duration::from_millis(20);
        let mut first = Box::pin(acquire_counted(&SEMAPHORE, &waiters));
        assert!(tokio::time::timeout(short, &mut first).await.is_err());
        let mut second = Box::pin(acquire_counted(&SEMAPHORE, &waiters));
        assert!(tokio::time::timeout(short, &mut second).await.is_err());
        assert_eq!(waiters.load(Ordering::SeqCst), 2);
        drop(second);
        assert_eq!(waiters.load(Ordering::SeqCst), 1);
        drop(held);
        let permit = first.await;
        assert_eq!(waiters.load(Ordering::SeqCst), 0);
        drop(permit);
    }

    fn dictation_waits(
        semaphore: &'static tokio::sync::Semaphore,
        waiters: &'static AtomicUsize,
        translation: &'static AtomicBool,
    ) -> DictationTurn {
        let turn = claim(semaphore, waiters, translation).unwrap();
        assert!(matches!(turn, DictationTurn::Waiting { .. }));
        // Not before the wait, so that a shortcut does not stop the translation.
        assert_eq!(waiters.load(Ordering::SeqCst), 0);
        turn
    }

    /// A dictation waits for a translation that gives way, and counts only while it waits (#458).
    #[test]
    fn dictation_gets_the_permit_of_a_translation() {
        static SEMAPHORE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        static WAITERS: AtomicUsize = AtomicUsize::new(0);
        static TRANSLATION: AtomicBool = AtomicBool::new(true);
        let held = SEMAPHORE.try_acquire().unwrap();
        let mut turn = dictation_waits(&SEMAPHORE, &WAITERS, &TRANSLATION);
        let holder = std::thread::spawn(move || {
            // On a busy machine the wait below can begin late, so look until it counts.
            let start = std::time::Instant::now();
            while WAITERS.load(Ordering::SeqCst) == 0 && start.elapsed().as_secs() < 5 {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert_eq!(WAITERS.load(Ordering::SeqCst), 1);
            // As `run_one_job` does: the flag goes just before the permit.
            TRANSLATION.store(false, Ordering::SeqCst);
            drop(held);
        });
        assert!(turn.wait(std::time::Duration::from_secs(5)));
        holder.join().unwrap();
        assert!(matches!(turn, DictationTurn::Held(_)));
        assert_eq!(WAITERS.load(Ordering::SeqCst), 0);
        assert!(SEMAPHORE.try_acquire().is_err());
        drop(turn);
        assert!(SEMAPHORE.try_acquire().is_ok());
    }

    #[test]
    fn dictation_wait_ends_at_its_limit() {
        static SEMAPHORE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        static WAITERS: AtomicUsize = AtomicUsize::new(0);
        static TRANSLATION: AtomicBool = AtomicBool::new(true);
        let _held = SEMAPHORE.try_acquire().unwrap();
        let mut turn = dictation_waits(&SEMAPHORE, &WAITERS, &TRANSLATION);
        let start = std::time::Instant::now();
        assert!(!turn.wait(std::time::Duration::from_millis(120)));
        assert!(start.elapsed() >= std::time::Duration::from_millis(120));
        assert!(matches!(turn, DictationTurn::Waiting { .. }));
        assert_eq!(WAITERS.load(Ordering::SeqCst), 0);
    }

    /// When the translation ends and other work takes the permit, the wait ends without its limit.
    #[test]
    fn dictation_wait_ends_when_other_work_takes_over() {
        static SEMAPHORE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        static WAITERS: AtomicUsize = AtomicUsize::new(0);
        static TRANSLATION: AtomicBool = AtomicBool::new(true);
        let _held = SEMAPHORE.try_acquire().unwrap();
        let mut turn = dictation_waits(&SEMAPHORE, &WAITERS, &TRANSLATION);
        TRANSLATION.store(false, Ordering::SeqCst);
        let start = std::time::Instant::now();
        assert!(!turn.wait(std::time::Duration::from_secs(5)));
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
        assert!(matches!(turn, DictationTurn::Waiting { .. }));
        assert_eq!(WAITERS.load(Ordering::SeqCst), 0);
    }

    /// Other work than a translation does not give way, so dictation is refused at once.
    #[test]
    fn dictation_is_refused_when_other_work_holds() {
        static SEMAPHORE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        static WAITERS: AtomicUsize = AtomicUsize::new(0);
        static TRANSLATION: AtomicBool = AtomicBool::new(false);
        let held = SEMAPHORE.try_acquire().unwrap();
        assert!(claim(&SEMAPHORE, &WAITERS, &TRANSLATION).is_none());
        assert_eq!(WAITERS.load(Ordering::SeqCst), 0);
        drop(held);
        let free = claim(&SEMAPHORE, &WAITERS, &TRANSLATION);
        assert!(matches!(free, Some(DictationTurn::Held(_))));
        assert_eq!(WAITERS.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn translation_flag_is_cleared_on_drop() {
        let holds = gives_way();
        assert!(HOLDER_GIVES_WAY.load(Ordering::SeqCst));
        drop(holds);
        assert!(!HOLDER_GIVES_WAY.load(Ordering::SeqCst));
    }

    /// Audio-only meetings retain the recording and start offset (Issue #224).
    #[test]
    fn record_only_meeting_saves_row_without_job() {
        let store = SqliteStore::open_in_memory().unwrap();
        let (translations, captions) = live_history();
        let switch = |at_ms, language: &str| mojiroku_core::LanguageSwitch {
            at_ms,
            language: language.into(),
        };
        let switches = [switch(0, "ja"), switch(42_000, "en")];
        let (job, note_error) = save_recording_and_maybe_enqueue(
            &store,
            &meeting_row("m1"),
            None,
            Some(-120),
            &translations,
            &captions,
            &switches,
            &[" 佐藤 ".into(), "Lee".into()],
            "価格を聞く\n",
        )
        .unwrap();

        assert_eq!((job, note_error), (None, None));
        assert_eq!(store.note("m1").unwrap(), "価格を聞く\n");
        assert_eq!(store.participants("m1").unwrap(), ["佐藤", "Lee"]);
        assert_eq!(store.get_language_switches("m1").unwrap(), switches);
        assert!(store.get_recording_detail("m1").unwrap().is_some());
        assert_eq!(store.get_mic_offset_ms("m1").unwrap(), Some(-120));
        assert_eq!(store.list_live_translations("m1").unwrap(), translations);
        assert_eq!(store.list_live_captions("m1").unwrap(), captions);
        assert!(store
            .list_jobs(&["pending", "running", "failed", "done", "canceled"])
            .unwrap()
            .is_empty());
    }

    #[test]
    fn meeting_with_params_queues_transcription() {
        let store = SqliteStore::open_in_memory().unwrap();
        let params = JobParams {
            diarize: false,
            stt_lang: None,
            transcription_model: String::new(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
            lang: "ja".into(),
        };
        // A list the store refuses (not starting at 0) loses neither the recording nor the job.
        let refused = [mojiroku_core::LanguageSwitch {
            at_ms: 5,
            language: "en".into(),
        }];
        let (job, note_error) = save_recording_and_maybe_enqueue(
            &store,
            &meeting_row("m2"),
            Some(&params),
            None,
            &[],
            &[],
            &refused,
            // A refused participant list does not stop the save either (Issue #489).
            &["sato@example.com".into()],
            // Nor does a note that is too long.
            &"あ".repeat(20_001),
        )
        .unwrap();
        let job = job.expect("job id");
        assert_eq!(note_error.as_deref(), Some("error.note.too_long"));
        assert_eq!(store.note("m2").unwrap(), "");
        assert!(store.get_language_switches("m2").unwrap().is_empty());
        assert!(store.participants("m2").unwrap().is_empty());

        let jobs = store.list_jobs(&["pending"]).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].id, job);
        assert_eq!(jobs[0].recording_id, "m2");
        assert_eq!(jobs[0].kind, "transcribe");
    }

    /// Verify clamping and i16 quantization.
    #[test]
    fn write_wav_clamps_and_roundtrips() {
        let samples = [0.0f32, 1.0, -1.0, 2.0, -2.0, 0.5];
        let path = std::env::temp_dir().join(format!(
            "mojiroku-write-wav-test-{}.wav",
            std::process::id()
        ));
        write_wav(&path, &samples, 16_000, 1).unwrap();

        let mut reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.sample_rate, 16_000);
        assert_eq!(spec.bits_per_sample, 16);
        let got: Vec<i16> = reader.samples::<i16>().map(|s| s.unwrap()).collect();
        let max = i16::MAX;
        let half = (0.5_f32 * max as f32) as i16; // Round down to 16383
        assert_eq!(got, vec![0, max, -max, max, -max, half]);

        let _ = std::fs::remove_file(&path);
    }

    /// Check missing Keychain accounts.
    #[test]
    fn get_secret_or_error_reports_missing() {
        let r = get_secret_or_error("__mojiroku_absent_secret_for_test__", "未設定です");
        assert_eq!(r, Err("未設定です".to_string()));
    }

    /// Pass through core errors beginning with error.*.
    #[test]
    fn core_err_strips_display_prefix_only_for_keys() {
        let keyed = mojiroku_core::CoreError::Model("error.model.download: req: timeout".into());
        assert_eq!(core_err(keyed), "error.model.download: req: timeout");

        let keyed_cal = mojiroku_core::CoreError::Calendar("error.calendar.not_connected".into());
        assert_eq!(core_err(keyed_cal), "error.calendar.not_connected");

        let plain = mojiroku_core::CoreError::Model("notion json: bad".into());
        assert_eq!(core_err(plain), "model error: notion json: bad");

        let io = mojiroku_core::CoreError::Io("error.backup.write: disk full".into());
        assert_eq!(core_err(io), "error.backup.write: disk full");
        let audio = mojiroku_core::CoreError::Audio("error.model.download: fake".into());
        assert_eq!(core_err(audio), "audio error: error.model.download: fake");

        // Include Db errors for speaker corrections (Issue #19).
        let db = mojiroku_core::CoreError::Db("error.segment.not_found".into());
        assert_eq!(core_err(db), "error.segment.not_found");
        let db_plain = mojiroku_core::CoreError::Db("boom".into());
        assert_eq!(core_err(db_plain), "db error: boom");
    }

    /// Accept regular files with supported extensions.
    #[test]
    fn check_import_source_accepts_only_supported_regular_files() {
        let dir =
            std::env::temp_dir().join(format!("mojiroku-import-check-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("meeting.M4A");
        std::fs::write(&audio, b"x").unwrap();
        assert_eq!(check_import_source(&audio), Ok(()));

        // Windows lets only administrators and developers make links.
        #[cfg(unix)]
        {
            let link = dir.join("link.mp3");
            std::os::unix::fs::symlink(&audio, &link).unwrap();
            assert_eq!(check_import_source(&link), Ok(()));
        }

        let text = dir.join("notes.txt");
        std::fs::write(&text, b"x").unwrap();
        assert_eq!(
            check_import_source(&text),
            Err("error.recording.unsupported_file".to_string())
        );
        assert_eq!(
            check_import_source(&dir.join("no_extension")),
            Err("error.recording.unsupported_file".to_string())
        );

        let folder = dir.join("folder.wav");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(
            check_import_source(&folder),
            Err("error.recording.not_a_file".to_string())
        );

        #[cfg(unix)]
        {
            let fifo = dir.join("pipe.wav");
            let made = std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap();
            assert!(made.success());
            assert_eq!(
                check_import_source(&fifo),
                Err("error.recording.not_a_file".to_string())
            );
        }

        assert!(check_import_source(&dir.join("missing.wav"))
            .unwrap_err()
            .starts_with("error.recording.copy_failed: "));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_sound_of_a_video_is_kept() {
        let videos = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/mojiroku-core/tests/fixtures");
        let dir = std::env::temp_dir().join(format!("mojiroku-video-{}", uuid::Uuid::new_v4()));
        copy_import(&videos.join("video-aac.mp4"), &dir, "a").unwrap();
        copy_import(&videos.join("video-pcm.mov"), &dir, "b").unwrap();
        let broken = dir.join("broken.mp4");
        std::fs::write(&broken, b"x").unwrap();
        assert!(copy_import(&broken, &dir, "c")
            .unwrap_err()
            .starts_with("error.recording.video_broken: "));
        std::fs::remove_file(&broken).unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["a.m4a", "b.wav"]);

        // The decoder of macOS, which playback uses, reads all of it: three seconds at 32 kHz.
        #[cfg(target_os = "macos")]
        {
            let wav = dir.join("a.wav");
            let done = std::process::Command::new("/usr/bin/afconvert")
                .args(["-f", "WAVE", "-d", "LEI16"])
                .args([&dir.join("a.m4a"), &wav])
                .status()
                .unwrap();
            assert!(done.success());
            let samples = (std::fs::metadata(&wav).unwrap().len() / 2) as i64;
            assert!((samples - 96_000).abs() < 8_000, "{samples} samples");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
