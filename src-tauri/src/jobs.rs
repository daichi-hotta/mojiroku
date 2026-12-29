//! Background job worker (ADR-0024).
//!
//! Separate capture from heavy transcription and diarization work.
//!
//! A job must never kill the worker. Convert both panics in spawn_blocking and core errors to
//! set_job_failed. Propagating a JoinError here would strand every later job.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use mojiroku_core::store::{CaptionTrack, Job, SqliteStore, TITLE_JOB_KIND, TRANSLATE_JOB_KIND};
use tauri::{AppHandle, Manager};

use crate::commands::audio_storage::{track, Track};
use crate::commands::transcription::{cached_summary_model_path, run_local_llm, TITLE_MAX_TOKENS};
use crate::commands::{
    acquire_heavy_job_permit, core_err, emit_job_update, gives_way, heavy_job_busy,
    job_progress_callback, resolve_models_dir, resolve_recordings_dir, try_acquire_heavy_job,
    JobUpdate,
};

/// Manage the worker wake channel as app state.
#[derive(Default)]
pub struct JobQueue {
    notify: tokio::sync::Notify,
    /// Running job ID and cancellation flag (Issue #114).
    running: std::sync::Mutex<Option<(String, Arc<AtomicBool>)>>,
}

/// Report interruption as canceled.
pub const JOB_CANCELED: &str = "error.job.canceled";
/// A translation that gave way to other work (ADR-0062): it goes back to `pending`.
pub const JOB_YIELDED: &str = "job.yielded";

impl JobQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Wake the worker after enqueueing pending work.
    pub fn wake(&self) {
        self.notify.notify_one();
    }

    /// Stops a job: sets the flag if it runs, otherwise cancels it while `pending` (Issue #388).
    /// Both checks hold the lock under which the worker starts a job or lets a translation give
    /// way, so neither can slip between them. True when the Stop was accepted.
    pub fn cancel(&self, store: &SqliteStore, job_id: &str) -> mojiroku_core::Result<bool> {
        let running = self.running.lock().unwrap();
        match running.as_ref() {
            Some((id, flag)) if id == job_id => {
                flag.store(true, Ordering::Relaxed);
                Ok(true)
            }
            _ => store.cancel_job(job_id),
        }
    }
}

/// Start once at the end of setup.
pub fn spawn_worker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Recover jobs left running by an abnormal exit.
        {
            let store = app.state::<SqliteStore>();
            match store.requeue_running_jobs() {
                Ok(n) if n > 0 => eprintln!("[jobs] 再起動継続: running {n} 本を pending へ復帰"),
                Ok(_) => {}
                Err(e) => eprintln!("[jobs] 起動時 requeue 失敗（新規ジョブは処理可）: {e}"),
            }
        }

        let mut kept_as_wav = crate::smaller_tracks::Kept::default();
        loop {
            // Fetch one pending job. Release State borrows before awaiting.
            let next = {
                let store = app.state::<SqliteStore>();
                store.next_pending_job()
            };
            match next {
                // A translation starts only when nothing is in the way (ADR-0062). It stays
                // `pending`, so Stop cancels it in the store at once.
                Ok(Some(job)) if job.kind == TRANSLATE_JOB_KIND && translation_must_wait(&app) => {
                    let queue = app.state::<JobQueue>();
                    tokio::select! {
                        _ = queue.notify.notified() => {}
                        _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                    }
                }
                Ok(Some(job)) => run_one_job(&app, job).await,
                Ok(None) => {
                    // Save space, or sleep until wake() when there is nothing to save. A stored
                    // permit prevents missed wakeups.
                    let queue = app.state::<JobQueue>();
                    crate::smaller_tracks::until(queue.notify.notified(), &app, &mut kept_as_wav)
                        .await;
                }
                Err(e) => {
                    // Retry temporary database errors after a short delay.
                    eprintln!("[jobs] next_pending_job 失敗、1s 後に再試行: {e}");
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
            }
        }
    });
}

/// Whether a translation must not start now: something is in the way or the permit is taken.
fn translation_must_wait(app: &AppHandle) -> bool {
    let outside = crate::transcript_translation::Outside::now(app);
    heavy_job_busy()
        || crate::transcript_translation::must_give_way(&app.state::<SqliteStore>(), outside)
}

/// Run one job without letting a panic escape.
async fn run_one_job(app: &AppHandle, job: Job) {
    let job_id = job.id.clone();
    let recording_id = job.recording_id.clone();
    let kind = job.kind.clone();

    // Mark running and register cancellation under one lock, then notify.
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let queue = app.state::<JobQueue>();
        let mut running = queue.running.lock().unwrap();
        match app.state::<SqliteStore>().set_job_running(&job_id) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => eprintln!("[jobs] set_job_running 失敗: {e}"),
        }
        *running = Some((job_id.clone(), Arc::clone(&cancel)));
    }
    emit_lifecycle(app, &job_id, &recording_id, &kind, "running", None, None);

    let translation = kind == TRANSLATE_JOB_KIND;
    // Show queued status while another heavy job runs.
    // A translation never waits for the permit: it gives way below instead.
    if !translation && heavy_job_busy() {
        let store = app.state::<SqliteStore>();
        let _ = store.set_job_stage(&job_id, "queued");
        emit_lifecycle(
            app,
            &job_id,
            &recording_id,
            &kind,
            "running",
            Some("queued"),
            None,
        );
    }

    // Serialize heavy ML jobs with the shared semaphore.
    let permit = if translation {
        try_acquire_heavy_job()
    } else {
        Some(acquire_heavy_job_permit().await)
    };
    if permit.is_some() {
        crate::live_translation::unload(app).await;
    }
    // A dictation waits only for work that gives way to it, such as a translation (ADR-0062, Issue #458).
    let translating = (translation && permit.is_some()).then(gives_way);

    let mut result = if cancel.load(Ordering::Relaxed) {
        Err(JOB_CANCELED.to_string())
    } else if permit.is_none() {
        Err(JOB_YIELDED.to_string())
    } else {
        match kind.as_str() {
            "transcribe" => run_transcribe(app, &job, Arc::clone(&cancel)).await,
            "diarize" => run_diarize(app, &job, Arc::clone(&cancel)).await,
            TITLE_JOB_KIND => run_title(app, &job, Arc::clone(&cancel)).await,
            // Returns only after the sidecar has ended, so the permit is released after it.
            TRANSLATE_JOB_KIND => {
                crate::transcript_translation::run(app, &job, Arc::clone(&cancel)).await
            }
            other => Err(format!("error.job.unknown_kind: {other}")),
        }
    };
    drop(translating);
    drop(permit); // Release before lightweight checks and notifications
    let store = app.state::<SqliteStore>();
    {
        let queue = app.state::<JobQueue>();
        let mut running = queue.running.lock().unwrap();
        *running = None;
        // A job that gave way waits in its place in the queue. Under the lock, so a Stop either
        // set the flag already (and wins) or finds the job `pending` in the store.
        if result.as_ref().is_err_and(|msg| msg == JOB_YIELDED) {
            result = Err(if cancel.load(Ordering::Relaxed) {
                JOB_CANCELED.to_string()
            } else {
                match store.requeue_job(&job_id) {
                    Ok(true) => {
                        // Still under the lock, so it never follows a Stop of the waiting job.
                        emit_lifecycle(app, &job_id, &recording_id, &kind, "pending", None, None);
                        return;
                    }
                    // The job is gone with its recording: there is nothing to report.
                    Ok(false) => return,
                    // Left `running`, nothing would pick it up before the next launch.
                    Err(e) => e.to_string(),
                }
            });
        }
    }

    // Save a final state so the app does not retry this job on every restart.
    match result {
        Ok(()) => {
            if let Err(e) = store.set_job_done(&job_id) {
                eprintln!("[jobs] set_job_done 失敗: {e}");
            }
            emit_lifecycle(app, &job_id, &recording_id, &kind, "done", None, None);
        }
        // Cancellation leaves the transcript untouched (Issue #114).
        Err(msg) if msg == JOB_CANCELED => {
            if let Err(e) = store.set_job_canceled(&job_id) {
                eprintln!("[jobs] set_job_canceled 失敗: {e}");
            }
            emit_lifecycle(app, &job_id, &recording_id, &kind, "canceled", None, None);
        }
        Err(msg) => {
            eprintln!("[jobs] ジョブ失敗 kind={kind} recording={recording_id}: {msg}");
            if let Err(e) = store.set_job_failed(&job_id, &msg) {
                eprintln!("[jobs] set_job_failed 失敗: {e}");
            }
            emit_lifecycle(
                app,
                &job_id,
                &recording_id,
                &kind,
                "failed",
                None,
                Some(&msg),
            );
        }
    }
}

/// Lifecycle updates omit progress counts.
pub(crate) fn emit_lifecycle(
    app: &AppHandle,
    job_id: &str,
    recording_id: &str,
    kind: &str,
    status: &str,
    stage: Option<&str>,
    error: Option<&str>,
) {
    emit_job_update(
        app,
        &JobUpdate {
            job_id: job_id.to_string(),
            recording_id: recording_id.to_string(),
            kind: kind.to_string(),
            status: status.to_string(),
            stage: stage.map(str::to_string),
            done: 0,
            total: None,
            error: error.map(str::to_string),
        },
    );
}

// Job implementations

/// Select audio tracks by source_type for transcription.
async fn run_transcribe(app: &AppHandle, job: &Job, cancel: Arc<AtomicBool>) -> Result<(), String> {
    let id = job.recording_id.clone();
    let models_dir = resolve_models_dir(app)?;
    let rec_dir = resolve_recordings_dir(app)?;

    // Read source_type and the meeting start offset (Issue #65). Older and single-track
    // recordings default to zero.
    // And the language switches (Issue #355): a re-run follows them whatever Settings says.
    // And the live captions, for the words that only they have (ADR-0077).
    // And the participants, also those added after the job was queued (Issue #481).
    let (source_type, mic_offset_ms, language_switches, mut live_captions, participants) = {
        let store = app.state::<SqliteStore>();
        let source_type = store
            .get_recording_detail(&id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "error.recording.not_found".to_string())?
            .recording
            .source_type;
        let offset = store
            .get_mic_offset_ms(&id)
            .map_err(|e| e.to_string())?
            .unwrap_or(0);
        let switches = store
            .get_language_switches(&id)
            .map_err(|e| e.to_string())?;
        let captions = store.list_live_captions(&id).map_err(|e| e.to_string())?;
        // Without the names the transcript is still worth having.
        let participants = store.participants(&id).unwrap_or_default();
        (source_type, offset, switches, captions, participants)
    };

    let plan = resolve_transcribe_plan(&rec_dir, &id, source_type, job.params.diarize)?;
    let stt_lang = job.params.stt_lang.clone();
    // The user's own terms first: names take only the room that they leave in the prompt (ADR-0059).
    let mut terms = job.params.terms.clone();
    let spelled: std::collections::HashSet<String> = terms
        .iter()
        .map(|t| mojiroku_core::store::person_key(t))
        .collect();
    terms.extend(
        participants
            .into_iter()
            .filter(|name| !spelled.contains(&mojiroku_core::store::person_key(name))),
    );
    let model = mojiroku_core::models::select_whisper_model(Some(&job.params.transcription_model));
    // Measured with Whisper only.
    let with_captions = model.engine == mojiroku_core::models::TranscriptionEngine::Whisper;
    let track = plan.caption_track();
    live_captions.retain(|c| with_captions && (track.is_none() || c.track == track));
    let diarization =
        mojiroku_core::models::select_diarization_engine(&job.params.diarization_model);
    let helper = crate::commands::transcription::transcription_helper()?;
    let lang = mojiroku_core::lang::Lang::from_code(&job.params.lang);
    let progress = job_progress_callback(app.clone(), job.id.clone(), id.clone(), job.kind.clone());

    // Run expensive core calls in spawn_blocking.
    let cancel_for_worker = Arc::clone(&cancel);
    let handle = tauri::async_runtime::spawn_blocking(move || -> Result<
        (
            mojiroku_core::Transcript,
            Vec<mojiroku_core::Speaker>,
            Vec<mojiroku_core::diarization::SpeakerEmbedding>,
        ),
        String,
    > {
        let _cancel = mojiroku_core::cancel::scope(cancel_for_worker);
        let cb = progress;
        let options = mojiroku_core::TranscriptionOptions {
            language: stt_lang.as_deref(),
            model,
            terms: &terms,
            language_switches: &language_switches,
            diarization,
            helper: Some(&helper),
            live_captions: &live_captions,
            ..Default::default()
        };
        match plan {
            TranscribePlan::DualTrack { mic, system } => mojiroku_core::transcribe_meeting_dual_track_with_options(
                &mic,
                &system,
                &models_dir,
                options,
                lang,
                mic_offset_ms,
                Some(&cb),
            )
            .map_err(core_err),
            TranscribePlan::Diarize(path) => mojiroku_core::transcribe_and_diarize_file_with_options(
                &path,
                &models_dir,
                options,
                lang,
                Some(&cb),
            )
            .map_err(core_err),
            TranscribePlan::SttOnly(path) => {
                mojiroku_core::transcribe_file_with_options(&path, &models_dir, options, Some(&cb))
                    .map(|t| (t, Vec::new(), Vec::new()))
                    .map_err(core_err)
            }
        }
    });
    let (transcript, speakers, embeddings) = match handle.await {
        Ok(r) => r?,
        Err(join) => return Err(format!("error.job.failed: {join}")),
    };

    // Check for last-minute cancellation before writing (Issue #114).
    if cancel.load(Ordering::Relaxed) {
        return Err(JOB_CANCELED.to_string());
    }
    // Replace text and speakers and fill missing file duration.
    let store = app.state::<SqliteStore>();
    store
        .replace_transcript(&id, &transcript, &speakers)
        .map_err(|e| e.to_string())?;
    // Save voiceprints after diarization for library matching (ADR-0018).
    if !embeddings.is_empty() {
        if let Err(e) = store.save_speaker_embeddings(
            &id,
            &embeddings,
            mojiroku_core::models::DEFAULT_DIAR_EMB_MODEL,
        ) {
            eprintln!("[jobs] 声紋の保存に失敗（本文は保存済み・照合のみ無効）: {e}");
        }
        auto_name_speakers(&store, job);
    }
    enqueue_auto_title(app, &store, job);
    Ok(())
}

/// Queue title generation after saving the transcript.
fn enqueue_auto_title(app: &AppHandle, store: &SqliteStore, job: &Job) {
    let wanted = match store.get_recording_detail(&job.recording_id) {
        Ok(Some(d)) => mojiroku_core::summarize::should_auto_title(&d.recording, &d.transcript),
        _ => false,
    };
    let has_model = resolve_models_dir(app)
        .and_then(|dir| cached_summary_model_path(app, &dir))
        .is_ok_and(|p| p.is_some());
    if !wanted || !has_model {
        return;
    }
    let id = uuid::Uuid::new_v4().to_string();
    if let Err(e) = store.enqueue_job(&id, &job.recording_id, TITLE_JOB_KIND, &job.params) {
        eprintln!("[jobs] タイトル生成ジョブを積めなかった（録音はそのまま）: {e}");
    }
}

/// Title generation failure must leave the recording usable (Issue #4).
async fn run_title(app: &AppHandle, job: &Job, cancel: Arc<AtomicBool>) -> Result<(), String> {
    let id = &job.recording_id;
    let transcript = {
        let store = app.state::<SqliteStore>();
        match store.get_recording_detail(id).map_err(|e| e.to_string())? {
            Some(d) if mojiroku_core::summarize::should_auto_title(&d.recording, &d.transcript) => {
                d.transcript
            }
            _ => return Ok(()),
        }
    };
    let models_dir = resolve_models_dir(app)?;
    let Some(model_path) = cached_summary_model_path(app, &models_dir)? else {
        return Ok(());
    };
    let lang = mojiroku_core::lang::Lang::from_code(&job.params.lang);
    let prompt = mojiroku_core::summarize::build_title_prompt(&transcript, lang);
    let raw = match run_local_llm(
        app,
        &model_path,
        &prompt,
        lang,
        Some(TITLE_MAX_TOKENS),
        None,
    )
    .await
    {
        Ok(raw) => raw,
        Err(e) => {
            eprintln!("[jobs] タイトル生成に失敗（既定名のまま）: {e}");
            return Ok(());
        }
    };
    let Some(title) = mojiroku_core::summarize::sanitize_title(&raw, lang) else {
        eprintln!("[jobs] タイトルとして使える出力が無かった（既定名のまま）");
        return Ok(());
    };
    // Skip writes after cancellation during generation (ADR-0046).
    if cancel.load(Ordering::Relaxed) {
        return Err(JOB_CANCELED.to_string());
    }
    let store = app.state::<SqliteStore>();
    let fits = store
        .get_recording_detail(id)
        .map_err(|e| e.to_string())?
        .is_some_and(|d| {
            mojiroku_core::summarize::is_default_title(d.recording.title.as_deref())
                // The title may name what the user removed meanwhile (ADR-0095).
                && d.transcript.segments.len() == transcript.segments.len()
        });
    if fits {
        store
            .rename_recording(id, Some(&title))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Rerun diarization and merge new assignments into the existing transcript.
async fn run_diarize(app: &AppHandle, job: &Job, cancel: Arc<AtomicBool>) -> Result<(), String> {
    use mojiroku_core::SourceType;

    let id = job.recording_id.clone();
    let models_dir = resolve_models_dir(app)?;
    let rec_dir = resolve_recordings_dir(app)?;

    // Read text, source type, speakers and voiceprints.
    let (mut transcript, source_type, old_pairs, old_speakers, old_voices, mic_offset_ms) = {
        let store = app.state::<SqliteStore>();
        let detail = store
            .get_recording_detail(&id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "error.recording.not_found".to_string())?;
        if detail.transcript.segments.is_empty() {
            // Require transcription first so turns can be assigned.
            return Err("error.job.no_transcript".to_string());
        }
        let old_emb = store
            .get_speaker_embeddings(&id)
            .map_err(|e| e.to_string())?;
        // Pair old speakers with available voiceprints for name transfer.
        let old_pairs: Vec<(mojiroku_core::Speaker, Vec<f32>)> = detail
            .speakers
            .iter()
            .filter_map(|sp| {
                old_emb
                    .iter()
                    .find(|voice| voice.speaker_id == sp.id)
                    .map(|voice| (sp.clone(), voice.vector.clone()))
            })
            .collect();
        let offset = store
            .get_mic_offset_ms(&id)
            .map_err(|e| e.to_string())?
            .unwrap_or(0);
        (
            detail.transcript,
            detail.recording.source_type,
            old_pairs,
            detail.speakers,
            old_emb,
            offset,
        )
    };

    // For meetings, use the system audio for the others, and the microphone for people in the same room.
    let mic = track(&rec_dir, &id, Track::Mic).filter(|_| source_type == SourceType::Live);
    let audio = match source_type {
        SourceType::Live | SourceType::System => {
            track(&rec_dir, &id, Track::System).ok_or("error.job.no_pertrack")?
        }
        SourceType::Mic | SourceType::File => find_primary_audio(&rec_dir, &id)?,
    };

    let engine = mojiroku_core::models::select_diarization_engine(&job.params.diarization_model);
    let helper = crate::commands::transcription::transcription_helper()?;
    let lang = mojiroku_core::lang::Lang::from_code(&job.params.lang);
    let progress = job_progress_callback(app.clone(), job.id.clone(), id.clone(), job.kind.clone());

    let cancel_for_worker = Arc::clone(&cancel);
    let handle = tauri::async_runtime::spawn_blocking(
        move || -> Result<
            (
                mojiroku_core::diarization::DiarizationResult,
                Option<mojiroku_core::room::Room>,
            ),
            String,
        > {
            let _cancel = mojiroku_core::cancel::scope(cancel_for_worker);
            let cb = progress;
            let helper = Some(helper.as_path());
            let diar = mojiroku_core::diarize_file(
                &audio,
                &models_dir,
                engine,
                helper,
                lang,
                Some(&cb),
            )
            .map_err(core_err)?;
            let Some(mic) = mic else {
                return Ok((diar, None));
            };
            let tracks = mojiroku_core::room::Tracks {
                mic: &mic,
                system: &audio,
                mic_offset_ms,
            };
            let online = diar.speakers.len();
            let room = mojiroku_core::people_in_the_room(
                tracks,
                &models_dir,
                engine,
                helper,
                online,
                lang,
                Some(&cb),
            );
            Ok((diar, room.map_err(core_err)?))
        },
    );
    let (mut diar, room) = match handle.await {
        Ok(r) => r?,
        Err(join) => return Err(format!("error.job.failed: {join}")),
    };
    // Check cancellation after diarization before changing assignments.
    if cancel.load(Ordering::Relaxed) {
        return Err(JOB_CANCELED.to_string());
    }

    // A re-run that finds no speech turns would erase the existing speakers. Keep the
    // current assignments and report it instead (Issue #102).
    if mojiroku_core::room::nobody_is_found_again(&old_speakers, &diar.turns, room.as_ref()) {
        return Err("error.job.no_speakers_found".to_string());
    }

    // The store brings back the speakers made by hand with their corrected lines (ADR-0060).
    let by_hand = app
        .state::<SqliteStore>()
        .speakers_of_corrections_only(&id)
        .map_err(|e| e.to_string())?;
    let mut found_before = old_speakers.clone();
    found_before.retain(|speaker| !by_hand.contains(&speaker.id));
    // Without a new look at the microphone's track, the people in the room stay as they are (ADR-0085).
    let room = room.unwrap_or_else(|| {
        mojiroku_core::room::Room::as_before(&found_before, &old_voices, diar.speakers.len(), lang)
    });

    // Merge new speakers without changing text.
    let speakers = if matches!(source_type, SourceType::Live | SourceType::System) {
        mojiroku_core::merge::reassign_meeting_speakers(
            &mut transcript,
            &diar,
            &room,
            mic_offset_ms,
            &old_speakers,
            lang,
        )
    } else {
        // From scratch, so labels from an older diarization do not survive (Issue #102).
        mojiroku_core::merge::reassign_speakers(&mut transcript, &diar);
        diar.speakers.clone()
    };

    diar.embeddings.extend_from_slice(room.embeddings());
    // Use new speaker and voiceprint pairs to restore display names.
    let new_pairs: Vec<(mojiroku_core::Speaker, Vec<f32>)> = speakers
        .iter()
        .filter_map(|sp| {
            diar.embeddings
                .iter()
                .find(|e| e.speaker_id == sp.id)
                .map(|e| (sp.clone(), e.vector.clone()))
        })
        .collect();
    let remap = mojiroku_core::diarization::carry_display_names(
        &old_pairs,
        &new_pairs,
        mojiroku_core::diarization::CARRY_DISPLAY_NAME_MIN_COS,
    );

    let store = app.state::<SqliteStore>();
    store
        .replace_speaker_assignments(
            &id,
            &transcript,
            &speakers,
            &diar.embeddings,
            mojiroku_core::models::DEFAULT_DIAR_EMB_MODEL,
            &remap,
        )
        .map_err(|e| e.to_string())?;
    auto_name_speakers(&store, job);
    Ok(())
}

/// Name speakers who clearly match the speaker library, when the job was queued with that
/// setting on (Issue #227, ADR-0058). Best effort: the transcript is already saved, so a
/// failure here only means nobody is named.
fn auto_name_speakers(store: &SqliteStore, job: &Job) {
    if !job.params.auto_name {
        return;
    }
    if let Err(e) = store.auto_name_speakers(&job.recording_id) {
        eprintln!("[jobs] auto-naming speakers failed (transcript saved): {e}");
    }
}

/// Transcription track configuration.
enum TranscribePlan {
    /// Meeting mic (self) and system (remote) tracks.
    DualTrack { mic: PathBuf, system: PathBuf },
    /// Transcribe and diarize one track.
    Diarize(PathBuf),
    /// Transcribe one track without diarization.
    SttOnly(PathBuf),
}

impl TranscribePlan {
    /// The track that the plan reads, or `None` when it reads both.
    fn caption_track(&self) -> Option<CaptionTrack> {
        match self {
            Self::DualTrack { .. } => None,
            Self::Diarize(path) | Self::SttOnly(path) => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                Some(match name.ends_with("-system") {
                    true => CaptionTrack::System,
                    false => CaptionTrack::Mic,
                })
            }
        }
    }
}

/// Choose tracks from source_type and available files.
fn resolve_transcribe_plan(
    rec_dir: &Path,
    id: &str,
    source_type: mojiroku_core::SourceType,
    diarize: bool,
) -> Result<TranscribePlan, String> {
    use mojiroku_core::SourceType;
    match source_type {
        SourceType::Live => {
            match (
                track(rec_dir, id, Track::Mic),
                track(rec_dir, id, Track::System),
            ) {
                (Some(mic), Some(system)) => Ok(TranscribePlan::DualTrack { mic, system }),
                // System only. Transcribe and separate remote speakers.
                (None, Some(system)) => Ok(TranscribePlan::Diarize(system)),
                // Mic only. Transcribe as one speaker.
                (Some(mic), None) => Ok(TranscribePlan::SttOnly(mic)),
                (None, None) => Err("error.job.no_pertrack".to_string()),
            }
        }
        // Mic-free meetings use the remote-only path (Issue #347).
        SourceType::System => track(rec_dir, id, Track::System)
            .map(TranscribePlan::Diarize)
            .ok_or_else(|| "error.job.no_pertrack".to_string()),
        SourceType::Mic | SourceType::File => {
            let path = find_primary_audio(rec_dir, id)?;
            if diarize {
                Ok(TranscribePlan::Diarize(path))
            } else {
                Ok(TranscribePlan::SttOnly(path))
            }
        }
    }
}

/// Find the primary audio file by recording ID. A folder that cannot be read is not a missing file.
fn find_primary_audio(rec_dir: &Path, id: &str) -> Result<PathBuf, String> {
    crate::commands::audio_storage::entries(rec_dir)?
        .into_iter()
        .map(|entry| entry.path())
        .find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(id))
        .ok_or_else(|| "error.job.no_audio".to_string())
}

#[cfg(test)]
mod tests {
    use super::{resolve_transcribe_plan, JobQueue, TranscribePlan};
    use mojiroku_core::store::{CaptionTrack, JobParams, SqliteStore};
    use mojiroku_core::SourceType;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    fn store_with_job(job_id: &str) -> SqliteStore {
        let store = SqliteStore::open_in_memory().unwrap();
        let rec = mojiroku_core::schemas::Recording {
            id: "r".into(),
            source_type: SourceType::File,
            title: None,
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-12-22T00:00:00Z".into(),
        };
        store.insert_recording_only(&rec).unwrap();
        let params = JobParams {
            diarize: false,
            stt_lang: None,
            transcription_model: String::new(),
            lang: "en".into(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
        };
        store
            .enqueue_job(job_id, "r", "transcribe", &params)
            .unwrap();
        store
    }

    #[test]
    fn stop_cancels_a_waiting_job_in_the_store() {
        let store = store_with_job("j");
        let queue = JobQueue::new();
        assert!(queue.cancel(&store, "j").unwrap());
        // The worker can no longer start it.
        assert!(!store.set_job_running("j").unwrap());
    }

    #[test]
    fn stop_sets_the_flag_of_the_running_job() {
        let store = store_with_job("j");
        let queue = JobQueue::new();
        assert!(store.set_job_running("j").unwrap());
        let flag = Arc::new(AtomicBool::new(false));
        *queue.running.lock().unwrap() = Some(("j".into(), Arc::clone(&flag)));
        assert!(queue.cancel(&store, "j").unwrap());
        assert!(flag.load(Ordering::Relaxed));
    }

    #[test]
    fn stop_refuses_an_ended_or_unknown_job() {
        let store = store_with_job("j");
        let queue = JobQueue::new();
        assert!(store.set_job_running("j").unwrap());
        store.set_job_done("j").unwrap();
        let other = Arc::new(AtomicBool::new(false));
        *queue.running.lock().unwrap() = Some(("other".into(), Arc::clone(&other)));
        assert!(!queue.cancel(&store, "j").unwrap());
        assert!(!queue.cancel(&store, "missing").unwrap());
        assert!(!other.load(Ordering::Relaxed));
    }

    #[test]
    fn a_recording_without_the_mic_diarizes_its_system_track() {
        let dir = std::env::temp_dir().join(format!("mojiroku-plan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(resolve_transcribe_plan(&dir, "r", SourceType::System, false).is_err());
        // The combined playback <id>.wav is not transcribed.
        std::fs::write(dir.join("r.wav"), b"").unwrap();
        std::fs::write(dir.join("r-system.wav"), b"").unwrap();
        // Speakers are detected even when the job did not ask, as for a meeting.
        match resolve_transcribe_plan(&dir, "r", SourceType::System, false) {
            Ok(TranscribePlan::Diarize(p)) => assert_eq!(p, dir.join("r-system.wav")),
            _ => panic!("expected speaker detection on the system track"),
        }
        // Tracks that were made smaller are found as well.
        std::fs::rename(dir.join("r-system.wav"), dir.join("r-system.flac")).unwrap();
        std::fs::write(dir.join("r-mic.flac"), b"").unwrap();
        match resolve_transcribe_plan(&dir, "r", SourceType::Live, false) {
            Ok(TranscribePlan::DualTrack { mic, system }) => assert_eq!(
                (mic, system),
                (dir.join("r-mic.flac"), dir.join("r-system.flac"))
            ),
            _ => panic!("expected both tracks"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_track_on_its_own_only_gets_its_own_live_captions() {
        let path = |name: &str| std::path::PathBuf::from("recordings").join(name);
        let (mic, system) = (path("r-mic.wav"), path("r-system.wav"));
        let track = |plan: TranscribePlan| plan.caption_track();
        assert_eq!(
            track(TranscribePlan::Diarize(system.clone())),
            Some(CaptionTrack::System)
        );
        for file in [mic.clone(), path("r.wav")] {
            assert_eq!(
                track(TranscribePlan::SttOnly(file)),
                Some(CaptionTrack::Mic)
            );
        }
        assert_eq!(track(TranscribePlan::DualTrack { mic, system }), None);
    }
}
