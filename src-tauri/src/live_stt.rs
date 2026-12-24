//! Live meeting transcription (ADR-0017).
//!
//! Periodically transcribe mic and system audio with Whisper during capture.
//!
//! Isolate model loading failures, inference errors and panics.
//!   Recording must continue even if preview stops.
//! Mix mic and system audio into one 16 kHz mono input per tick.
//!   Assign speakers only after recording stops.
//! Drain committed audio and transcribe only the remaining tail
//!   to bound memory and work per tick on long meetings.
//! Filter silence with VAD and skip silent tails
//!   to avoid Whisper hallucinations on raw silence.
//!
//! Since ADR-0035, a present VAD model handles quiet nonzero tails; the RMS gate
//! below is only a fallback when VAD is unavailable. Digital silence is always skipped.
//!
//! Since ADR-0048, the captions shown are also kept for the whole meeting (outside the
//! 80-line display window) and saved with the recording at Stop as its live transcript.
//! The final dual-track transcript stays the authoritative one.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use mojiroku_core::models::{DEFAULT_VAD_MODEL, DEFAULT_WHISPER_MODEL};
use mojiroku_core::store::{LiveCaptionArchive, SavedLiveCaption};
use mojiroku_core::stt::{SttEngine, WhisperStt};

use crate::audio::spool::SharedPcm;
use crate::meeting_language::MeetingLanguageHandle;
use crate::system_audio::{mix_mono, rms, to_playback_mono};

/// Shared live mic buffer and native format.
pub type MicHandle = (Arc<SharedPcm>, u32, u16);
/// Shared mono system buffer and rate.
pub type SystemHandle = (Arc<SharedPcm>, u32);

/// Internal Whisper input rate.
const TARGET_RATE: u32 = 16_000;
/// Target interval. Slow inference can overrun it.
const TICK: Duration = Duration::from_millis(3500);
/// Minimum tail length for useful Whisper context.
const MIN_TAIL_MS: u64 = 2000;
/// Keep the end provisional for the next tick.
const COMMIT_GUARD_MS: u64 = 1500;
/// Limit growth when continuous speech prevents commits.
const MAX_TAIL_MS: u64 = 14000;
/// Drop older committed lines from display only. Archive every line.
const MAX_LINES: usize = 80;
/// RMS silence threshold for tails without VAD.
const SILENCE_RMS: f32 = 1e-3;
/// Check for stop requests at this interval.
const SLEEP_STEP: Duration = Duration::from_millis(80);

/// Let VAD classify quiet speech; retain the old noise guard without a VAD model.
fn skip_silent_tail(tail: &[f32], vad_available: bool) -> bool {
    if vad_available {
        tail.iter().all(|sample| *sample == 0.0)
    } else {
        rms(tail) < SILENCE_RMS
    }
}

/// Live UI line. Committed lines are final.
#[derive(Clone, Serialize)]
pub struct LiveLine {
    pub id: u64,
    pub text: String,
    pub committed: bool,
    /// The language its window was decoded in. A window that began before a language switch
    /// ends after it, so the UI cannot tell this from the moment of the switch (Issue #357).
    pub language: Option<String>,
}

/// A committed caption and its language.
type CommittedLine = (String, Option<String>);

#[derive(Clone, Serialize)]
struct LivePayload {
    session_id: String,
    lines: Vec<LiveLine>,
}

/// Session with stop flag and worker join handle.
pub struct LiveSttSession {
    session_id: String,
    app: AppHandle,
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
    /// Shared with the worker so lines committed before a worker panic are still saved.
    archive: Arc<Mutex<LiveCaptionArchive>>,
}

/// Managed state shared by all meeting teardown paths.
pub struct LiveSttState(pub Mutex<Option<LiveSttSession>>);

impl LiveSttState {
    pub fn new() -> Self {
        Self(Mutex::new(None))
    }
}

impl Default for LiveSttState {
    fn default() -> Self {
        Self::new()
    }
}

/// Start optional live transcription.
/// `language` is the meeting's language list (Issue #365): the worker reads its last entry
/// before every window, so a switch reaches the next window without a restart.
/// `terms` (Settings' list, ADR-0059) is captured the same way.
pub fn start(
    state: &LiveSttState,
    app: AppHandle,
    models_dir: std::path::PathBuf,
    mic: Option<MicHandle>,
    system: Option<SystemHandle>,
    language: MeetingLanguageHandle,
    terms: Vec<String>,
) {
    // Stop any previous worker before starting another.
    stop(state);

    let session_id = uuid::Uuid::new_v4().to_string();
    let worker_session = session_id.clone();
    let worker_app = app.clone();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_for_worker = Arc::clone(&stop_flag);
    let archive = Arc::new(Mutex::new(LiveCaptionArchive::new()));
    let archive_for_worker = Arc::clone(&archive);
    let handle = std::thread::spawn(move || {
        // Isolate worker panics from recording.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_worker(
                &worker_app,
                &worker_session,
                &models_dir,
                mic,
                system,
                &language,
                &terms,
                &stop_for_worker,
                &archive_for_worker,
            );
        }));
        if result.is_err() {
            eprintln!("ライブ文字起こしワーカーが panic（ライブ表示なし・録音は継続）");
        }
    });

    *state.0.lock().unwrap() = Some(LiveSttSession {
        session_id,
        app,
        stop: stop_flag,
        handle,
        archive,
    });
}

/// Stop and join the live worker on teardown.
/// The live transcript is dropped; Stop-and-save uses `stop_and_take`.
pub fn stop(state: &LiveSttState) {
    let _ = stop_and_take(state);
}

/// Stop and join like `stop`, then return the session's live transcript for saving
/// (ADR-0048): every committed line plus the unfinished tail last shown. Empty when no
/// session ran or live captions were unavailable.
pub fn stop_and_take(state: &LiveSttState) -> Vec<SavedLiveCaption> {
    let session = state.0.lock().unwrap().take();
    let Some(s) = session else {
        return Vec::new();
    };
    s.stop.store(true, Ordering::Relaxed);
    crate::live_translation::cancel_session(&s.app, &s.session_id);
    let _ = s.handle.join();
    let archive = std::mem::take(&mut *lock_archive(&s.archive));
    archive.into_rows()
}

/// The worker may have panicked while holding the lock; its data is still valid.
fn lock_archive(
    archive: &Mutex<LiveCaptionArchive>,
) -> std::sync::MutexGuard<'_, LiveCaptionArchive> {
    archive
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn session_id(state: &LiveSttState) -> Option<String> {
    state
        .0
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.session_id.clone())
}

/// Copy only unread samples from the shared buffer.
fn take_new(buf: &SharedPcm, consumed: &mut u64) -> (Vec<f32>, bool) {
    let (new_consumed, samples, skipped) = buf.snapshot_from(*consumed);
    *consumed = new_consumed;
    (samples, skipped)
}

/// Resynchronize by aligning the most recent samples of both buffers.
fn tail_align(a: &mut Vec<f32>, b: &mut Vec<f32>) {
    let n = a.len().min(b.len());
    let da = a.len() - n;
    let db = b.len() - n;
    a.drain(..da);
    b.drain(..db);
}

fn ms_to_samples(ms: u64) -> usize {
    (ms * TARGET_RATE as u64 / 1000) as usize
}

/// Discard the first n samples from both 16 kHz buffers.
fn drain_front(mic16k: &mut Vec<f32>, sys16k: &mut Vec<f32>, n: usize) {
    let m = n.min(mic16k.len());
    mic16k.drain(..m);
    let s = n.min(sys16k.len());
    sys16k.drain(..s);
}

/// Keep retry buffers bounded when inference cannot produce a drain point.
fn bound_failed_tail(mic16k: &mut Vec<f32>, sys16k: &mut Vec<f32>, tail_ms: u64) {
    let drop_ms = tail_ms.saturating_sub(MAX_TAIL_MS);
    if drop_ms > 0 {
        drain_front(mic16k, sys16k, ms_to_samples(drop_ms));
    }
}

/// Sleep in short intervals until the next tick or stop request.
fn sleep_remainder(t0: Instant, stop: &AtomicBool) {
    while t0.elapsed() < TICK {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(SLEEP_STEP);
    }
}

fn payload(
    session: &str,
    count: u64,
    committed: &VecDeque<CommittedLine>,
    live: &[String],
    live_language: Option<&str>,
) -> LivePayload {
    let lines = committed
        .iter()
        .enumerate()
        .map(|(index, (text, language))| LiveLine {
            id: count - committed.len() as u64 + index as u64,
            text: text.clone(),
            committed: true,
            language: language.clone(),
        })
        .chain(live.iter().enumerate().map(|(index, text)| LiveLine {
            id: count + index as u64,
            text: text.clone(),
            committed: false,
            language: live_language.map(str::to_owned),
        }))
        .collect();
    LivePayload {
        session_id: session.to_owned(),
        lines,
    }
}

fn emit<R: tauri::Runtime>(
    app: &AppHandle<R>,
    session: &str,
    count: u64,
    committed: &VecDeque<CommittedLine>,
    live: &[String],
    live_language: Option<&str>,
    archive: &Mutex<LiveCaptionArchive>,
) {
    // Keep the saved tail equal to what the UI shows, under the same caption IDs.
    lock_archive(archive).set_tail(count, live);
    let _ = app.emit(
        "meeting://live",
        payload(session, count, committed, live, live_language),
    );
}

/// Commit one line: the display window and the saved archive get it under the same ID.
fn commit_line(
    committed: &mut VecDeque<CommittedLine>,
    count: &mut u64,
    archive: &mut LiveCaptionArchive,
    text: String,
    language: Option<&str>,
) {
    archive.commit(*count, &text);
    committed.push_back((text, language.map(str::to_owned)));
    *count += 1;
    if committed.len() > MAX_LINES {
        committed.pop_front();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_worker<R: tauri::Runtime>(
    app: &AppHandle<R>,
    session: &str,
    models_dir: &std::path::Path,
    mic: Option<MicHandle>,
    system: Option<SystemHandle>,
    language: &MeetingLanguageHandle,
    terms: &[String],
    stop: &AtomicBool,
    archive: &Mutex<LiveCaptionArchive>,
) {
    // Load Whisper with VAD. Missing models disable preview.
    let whisper_path = models_dir.join(DEFAULT_WHISPER_MODEL);
    if !whisper_path.exists() {
        return;
    }
    let vad_path = models_dir.join(DEFAULT_VAD_MODEL);
    let vad = if vad_path.exists() {
        Some(vad_path)
    } else {
        None
    };
    let vad_available = vad.is_some();
    // Reserve the shared slot during model loading too; recording capture is independent.
    let load_permit = loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if let Some(permit) = crate::commands::try_acquire_live_job() {
            break permit;
        }
        std::thread::sleep(SLEEP_STEP);
    };
    let engine = match WhisperStt::load(&whisper_path, vad).map(|e| e.with_terms(terms)) {
        // The early gate may admit quiet tails only if a VAD failure cannot decode raw audio.
        Ok(e) if vad_available => e.with_required_vad(),
        Ok(e) => e,
        Err(_) => return,
    };

    drop(load_permit);

    // Uncommitted 16 kHz mono samples. Drain committed audio.
    let mut mic16k: Vec<f32> = Vec::new();
    let mut sys16k: Vec<f32> = Vec::new();
    let mut mic_consumed: u64 = 0;
    let mut sys_consumed: u64 = 0;
    let mut committed: VecDeque<CommittedLine> = VecDeque::new();
    let mut committed_count = 0;
    emit(
        app,
        session,
        committed_count,
        &committed,
        &[],
        None,
        archive,
    );

    while !stop.load(Ordering::Relaxed) {
        let t0 = Instant::now();

        // 1. Read new samples. If spool flushing passed either reader,
        //    discard local buffers and realign chunk ends. A long inference pause can cost a few
        //    seconds of preview.
        let (new_mic, mic_skipped) = match &mic {
            Some((buf, _, _)) => take_new(buf, &mut mic_consumed),
            None => (Vec::new(), false),
        };
        let (new_sys, sys_skipped) = match &system {
            Some((buf, _)) => take_new(buf, &mut sys_consumed),
            None => (Vec::new(), false),
        };
        if mic_skipped || sys_skipped {
            mic16k.clear();
            sys16k.clear();
        }
        if let Some((_, rate, ch)) = &mic {
            if !new_mic.is_empty() {
                mic16k.extend_from_slice(&to_playback_mono(new_mic, *ch, *rate, TARGET_RATE));
            }
        }
        if let Some((_, rate)) = &system {
            if !new_sys.is_empty() {
                // System audio is already mono.
                sys16k.extend_from_slice(&to_playback_mono(new_sys, 1, *rate, TARGET_RATE));
            }
        }
        if (mic_skipped || sys_skipped) && mic.is_some() && system.is_some() {
            tail_align(&mut mic16k, &mut sys16k);
        }

        // 2. Use the shorter length so both tracks cover the tail.
        let len = match (&mic, &system) {
            (Some(_), Some(_)) => mic16k.len().min(sys16k.len()),
            (Some(_), None) => mic16k.len(),
            (None, Some(_)) => sys16k.len(),
            (None, None) => 0,
        };
        let tail_ms = len as u64 * 1000 / TARGET_RATE as u64;
        if tail_ms < MIN_TAIL_MS {
            sleep_remainder(t0, stop);
            continue;
        }

        // Yield to heavy jobs to avoid memory spikes on 16 GB machines. Discard excess preview
        // audio during pauses.
        let Some(permit) = crate::commands::try_acquire_live_job() else {
            if tail_ms > MAX_TAIL_MS {
                drain_front(
                    &mut mic16k,
                    &mut sys16k,
                    ms_to_samples(tail_ms - MAX_TAIL_MS),
                );
            }
            sleep_remainder(t0, stop);
            continue;
        };
        let tail = mix_mono(
            mic16k.get(..len).unwrap_or(&[]),
            sys16k.get(..len).unwrap_or(&[]),
        );

        // 3. Skip silent tails to avoid hallucinations.
        if skip_silent_tail(&tail, vad_available) {
            if tail_ms > MAX_TAIL_MS {
                drain_front(
                    &mut mic16k,
                    &mut sys16k,
                    ms_to_samples(tail_ms - COMMIT_GUARD_MS),
                );
            }
            drop(permit);
            emit(
                app,
                session,
                committed_count,
                &committed,
                &[],
                None,
                archive,
            );
            sleep_remainder(t0, stop);
            continue;
        }

        // 4. Transcribe the tail. Skip this preview on error.
        //    Keep committed lines. Transcribe the tail again in the current language.
        let window_language = crate::meeting_language::current(language);
        let transcript = match engine.transcribe(&tail, window_language.as_deref()) {
            Ok(t) => t,
            Err(_) => {
                drop(permit);
                bound_failed_tail(&mut mic16k, &mut sys16k, tail_ms);
                sleep_remainder(t0, stop);
                continue;
            }
        };

        drop(permit);

        // 5. Commit segments ending before the guard interval.
        let commit_ms = tail_ms.saturating_sub(COMMIT_GUARD_MS);
        let mut live: Vec<String> = Vec::new();
        let mut max_committed_end_ms: u64 = 0;
        for seg in &transcript.segments {
            let text = seg.text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            if seg.end_ms <= commit_ms {
                commit_line(
                    &mut committed,
                    &mut committed_count,
                    &mut lock_archive(archive),
                    text,
                    window_language.as_deref(),
                );
                max_committed_end_ms = max_committed_end_ms.max(seg.end_ms);
            } else {
                live.push(text);
            }
        }

        // 6. Drain committed samples to bound memory and work.
        let drop_ms = if max_committed_end_ms > 0 {
            max_committed_end_ms
        } else if tail_ms > MAX_TAIL_MS {
            tail_ms - COMMIT_GUARD_MS
        } else {
            0
        };
        if drop_ms > 0 {
            drain_front(&mut mic16k, &mut sys16k, ms_to_samples(drop_ms));
        }

        // 7. Send committed and provisional lines.
        emit(
            app,
            session,
            committed_count,
            &committed,
            &live,
            window_language.as_deref(),
            archive,
        );

        sleep_remainder(t0, stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Replay real audio at capture speed while the actual sidecar shares the ML slot.
    /// Output is intentionally local: source captions may contain personal data.
    #[test]
    #[ignore = "requires MOJIROKU_LIVE_AUDIO, MODELS, SIDECAR, TRANSLATION_MODEL, and OUTPUT"]
    fn real_audio_live_worker_with_translation() {
        use tauri::Listener;
        use tauri_plugin_shell::ShellExt;
        let env_path = |suffix: &str| {
            std::path::PathBuf::from(
                std::env::var(format!("MOJIROKU_LIVE_{suffix}")).expect(suffix),
            )
        };
        let audio = mojiroku_core::audio::decode_to_pcm16k_mono(env_path("AUDIO")).unwrap();
        let models = env_path("MODELS");
        let sidecar = env_path("SIDECAR");
        let model = env_path("TRANSLATION_MODEL");
        let output = env_path("OUTPUT");
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_shell::init())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let listener = app.listen("meeting://live", move |event| {
            let value: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
            let _ = send.send(value);
        });
        let buffer = Arc::new(SharedPcm::new());
        let stop = Arc::new(AtomicBool::new(false));
        let worker_app = app.handle().clone();
        let worker_buffer = buffer.clone();
        let worker_stop = stop.clone();
        let worker = std::thread::spawn(move || {
            run_worker(
                &worker_app,
                "real-audio-test",
                &models,
                Some((worker_buffer, TARGET_RATE, 1)),
                None,
                &MeetingLanguageHandle::default(),
                &[],
                &worker_stop,
                &Mutex::new(LiveCaptionArchive::new()),
            )
        });
        let translator_app = app.handle().clone();
        let translator = std::thread::spawn(move || {
            let mut seen = std::collections::HashSet::new();
            let mut rows = Vec::new();
            while let Ok(snapshot) = receive.recv() {
                for line in snapshot["lines"].as_array().unwrap() {
                    if line["committed"] != true || !seen.insert(line["id"].as_u64().unwrap()) {
                        continue;
                    }
                    let text = line["text"].as_str().unwrap();
                    let target = if text
                        .chars()
                        .any(|ch| ('\u{3040}'..='\u{30ff}').contains(&ch))
                    {
                        "en"
                    } else {
                        "ja"
                    };
                    let started = Instant::now();
                    let permit =
                        tauri::async_runtime::block_on(crate::commands::acquire_heavy_job_permit());
                    let wait_ms = started.elapsed().as_millis();
                    let prompt = crate::live_translation::test_prompt(text);
                    let token = tokio_util::sync::CancellationToken::new();
                    let command = translator_app.shell().command(&sidecar).args([
                        "--translate",
                        model.to_str().unwrap(),
                        prompt.0.to_str().unwrap(),
                        target,
                        "--no-think",
                    ]);
                    let translated =
                        tauri::async_runtime::block_on(crate::live_translation::run_child(
                            command,
                            &token,
                            Duration::from_secs(30),
                        ))
                        .unwrap();
                    drop(permit);
                    rows.push(serde_json::json!({"source_id":line["id"], "source":text, "target":target,
                        "translation":translated, "wait_ms":wait_ms, "total_ms":started.elapsed().as_millis()}));
                }
            }
            rows
        });
        let capture_started = Instant::now();
        let mut max_capture_late_ms = 0;
        for (index, chunk) in audio.chunks(ms_to_samples(100)).enumerate() {
            let due = capture_started + Duration::from_millis(index as u64 * 100);
            if let Some(wait) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
            max_capture_late_ms = max_capture_late_ms.max(due.elapsed().as_millis());
            buffer.push(chunk);
            // Exercise the same bounded spool retention as capture workers.
            buffer.take_flush_chunk(ms_to_samples(30000));
        }
        // A padded fixture gives the worker time to commit the last utterance.
        stop.store(true, Ordering::Relaxed);
        worker.join().unwrap();
        app.unlisten(listener);
        let rows = translator.join().unwrap();
        assert!(
            rows.len() >= 2,
            "real speech must yield multiple translated captions"
        );
        assert!(rows.iter().any(|r| r["target"] == "ja"));
        assert!(rows.iter().any(|r| r["target"] == "en"));
        std::fs::write(
            output,
            serde_json::to_vec_pretty(&serde_json::json!({
            "audio_seconds":audio.len() as f64 / TARGET_RATE as f64,
            "max_capture_late_ms":max_capture_late_ms, "rows":rows}))
            .unwrap(),
        )
        .unwrap();
        eprintln!("live replay: capture lateness maximum={max_capture_late_ms}ms");
    }

    #[test]
    fn caption_ids_survive_commitment_and_window_eviction() {
        let ja = Some("ja".to_owned());
        let mut committed = VecDeque::from([("first".to_owned(), ja.clone())]);
        let before = payload("one", 1, &committed, &["draft".into()], Some("ja"));
        committed.push_back(("draft".into(), ja));
        committed.pop_front();
        let after = payload("one", 2, &committed, &["new".into()], Some("en"));
        assert_eq!(before.lines[1].id, after.lines[0].id);
        assert_eq!(before.lines[1].text, after.lines[0].text);
        assert!(!before.lines[1].committed && after.lines[0].committed);
        assert_ne!(after.lines[0].id, after.lines[1].id);
        // Each line keeps the language of its own window after a switch.
        assert_eq!(after.lines[0].language.as_deref(), Some("ja"));
        assert_eq!(after.lines[1].language.as_deref(), Some("en"));
        assert_ne!(
            after.session_id,
            payload("two", 0, &VecDeque::new(), &[], None).session_id
        );
    }

    #[test]
    fn saved_captions_keep_every_line_under_the_ids_the_ui_saw() {
        let mut committed = VecDeque::new();
        let mut count = 0;
        let mut archive = LiveCaptionArchive::new();
        for index in 0..200 {
            commit_line(
                &mut committed,
                &mut count,
                &mut archive,
                format!("line {index}"),
                None,
            );
        }
        let shown = payload("one", count, &committed, &["draft".into()], None);
        assert_eq!(shown.lines.len(), MAX_LINES + 1);
        archive.set_tail(count, &["draft".into()]);
        let saved = archive.into_rows();
        assert_eq!(saved.len(), 201);
        for line in &shown.lines {
            let row = saved
                .iter()
                .find(|row| row.caption_id == line.id as i64)
                .expect("every shown line is saved");
            assert_eq!(row.text, line.text);
            assert_eq!(row.committed, line.committed);
        }
    }

    #[test]
    fn a_new_language_reaches_the_next_window() {
        use crate::meeting_language::{begin, current, set, MeetingLanguageState};
        let state = MeetingLanguageState::default();
        begin(&state, "ja");
        let worker_handle = Arc::clone(&state.0);
        assert_eq!(current(&worker_handle).as_deref(), Some("ja"));
        set(&state, "en").unwrap();
        assert_eq!(current(&worker_handle).as_deref(), Some("en"));
    }

    #[test]
    fn stopping_without_a_session_saves_no_captions() {
        assert!(stop_and_take(&LiveSttState::new()).is_empty());
    }

    #[test]
    fn repeated_inference_failures_keep_a_bounded_aligned_tail() {
        let mut mic = Vec::new();
        let mut system = Vec::new();
        for tick in 0..20 {
            mic.extend(vec![tick as f32; ms_to_samples(3500)]);
            system.extend(vec![-(tick as f32); ms_to_samples(3500)]);
            let tail_ms = mic.len() as u64 * 1000 / TARGET_RATE as u64;
            bound_failed_tail(&mut mic, &mut system, tail_ms);
            assert!(mic.len() <= ms_to_samples(MAX_TAIL_MS));
            assert_eq!(mic.len(), system.len());
            assert_eq!(mic.last(), Some(&(tick as f32)));
        }
        assert!(mic.iter().zip(&system).all(|(a, b)| *a == -*b));
    }

    #[test]
    fn quiet_live_tail_reaches_vad_below_the_old_rms_gate() {
        let tail: Vec<f32> = (0..ms_to_samples(3500))
            .map(|i| (i as f32 * 0.1).sin() * 0.0003 * 2.0_f32.sqrt())
            .collect();
        assert!(rms(&tail) < SILENCE_RMS);
        assert!(
            !skip_silent_tail(&tail, true),
            "quiet speech must reach VAD"
        );
        assert!(skip_silent_tail(&tail, false), "keep the guard without VAD");
    }

    #[test]
    fn live_silence_is_skipped_with_or_without_vad() {
        for vad_available in [false, true] {
            assert!(skip_silent_tail(&[], vad_available));
            assert!(skip_silent_tail(
                &vec![0.0; ms_to_samples(14000)],
                vad_available
            ));
            assert!(!skip_silent_tail(
                &vec![0.02; ms_to_samples(3500)],
                vad_available
            ));
        }
    }

    #[test]
    fn tail_align_trims_heads_to_equal_len() {
        // Trim the longer buffer at the front to align ends.
        let mut a = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let mut b = vec![10.0, 20.0, 30.0];
        tail_align(&mut a, &mut b);
        assert_eq!(a, vec![3.0, 4.0, 5.0]);
        assert_eq!(b, vec![10.0, 20.0, 30.0]);
        // Equal lengths stay unchanged. Empty buffers are safe.
        let mut c = vec![1.0];
        let mut d = Vec::new();
        tail_align(&mut c, &mut d);
        assert!(c.is_empty() && d.is_empty());
    }

    #[test]
    fn take_new_tracks_absolute_index_and_skip() {
        let buf = SharedPcm::new();
        buf.push(&[1.0, 2.0, 3.0, 4.0]);
        let mut consumed = 0u64;
        let (s, skipped) = take_new(&buf, &mut consumed);
        assert_eq!((s.len(), skipped, consumed), (4, false, 4));
        // Flushing already consumed samples does not skip audio.
        buf.take_flush_chunk(0);
        buf.push(&[5.0, 6.0]);
        let (s, skipped) = take_new(&buf, &mut consumed);
        assert_eq!((s, skipped, consumed), (vec![5.0, 6.0], false, 6));
        // Detect when flushing passes the reader.
        buf.push(&[7.0, 8.0]);
        buf.take_flush_chunk(0);
        buf.push(&[9.0]);
        let mut stale = 6u64; // Samples 7 and 8 were flushed before reading
        let (s, skipped) = take_new(&buf, &mut stale);
        assert_eq!((s, skipped, stale), (vec![9.0], true, 9));
    }
}
