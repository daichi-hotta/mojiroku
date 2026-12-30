//! Live transcription of a meeting (ADR-0017) or of a microphone recording (#473).
//!
//! Periodically transcribe mic and system audio with Whisper during capture. How the captions of
//! the two tracks come about is in `mojiroku_core::live` (ADR-0073); this is the worker thread
//! around it.
//!
//! Isolate model loading failures, inference errors and panics.
//!   Recording must continue even if preview stops.
//!
//! Since ADR-0035, a present VAD model handles quiet nonzero tails; without one a level decides.
//!
//! Since ADR-0048, the captions shown are also kept for the whole recording (outside the
//! 80-line display window) and saved with the recording at Stop as its live transcript.
//! The final transcript stays the authoritative one.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use mojiroku_core::live::LiveCaptions;
use mojiroku_core::models::{DEFAULT_VAD_MODEL, DEFAULT_WHISPER_MODEL};
use mojiroku_core::store::{CaptionTrack, LiveCaptionArchive, SavedLiveCaption};
use mojiroku_core::stt::WhisperStt;

use crate::audio::spool::SharedPcm;
use crate::meeting_language::MeetingLanguageHandle;
use crate::system_audio::to_playback_mono;

/// Shared live mic buffer and native format.
pub type MicHandle = (Arc<SharedPcm>, u32, u16);
/// Shared mono system buffer and rate.
pub type SystemHandle = (Arc<SharedPcm>, u32);

/// Internal Whisper input rate.
const TARGET_RATE: u32 = 16_000;
/// Target interval. Slow inference can overrun it.
const TICK: Duration = Duration::from_millis(3500);
/// A recording in which nobody talks for this long may have been forgotten.
const NOBODY_TALKS: Duration = Duration::from_secs(15 * 60);
/// Captions keep 28 seconds of sound while they wait. After more, words may be missing.
const HEARS_ALL: Duration = Duration::from_secs(25);
/// Check for stop requests at this interval.
const SLEEP_STEP: Duration = Duration::from_millis(80);

/// Live UI line. Committed lines are final.
#[derive(Clone, Serialize)]
pub struct LiveLine {
    pub id: u64,
    pub text: String,
    pub committed: bool,
    /// The language its window was decoded in. A window that began before a language switch
    /// ends after it, so the UI cannot tell this from the moment of the switch (Issue #357).
    pub language: Option<String>,
    /// Whose voice it is: the user's microphone or the sound of the Mac.
    pub track: CaptionTrack,
    /// When it was said, on one clock for both tracks.
    pub start_ms: u64,
}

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
                &|| crate::commands::recording::remind_that_nobody_talks(&worker_app),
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

/// Stop and join the live worker on teardown. The live transcript is dropped.
pub fn stop(state: &LiveSttState) {
    if let Some(session) = detach(state) {
        session.finish();
    }
}

/// Tell the worker to stop without waiting for it: a run of Whisper ends only when it is done.
/// Afterwards the state is free for the next recording.
pub fn detach(state: &LiveSttState) -> Option<LiveSttSession> {
    let session = state.0.lock().unwrap().take()?;
    session.stop.store(true, Ordering::Relaxed);
    crate::live_translation::cancel_session(&session.app, &session.session_id);
    Some(session)
}

impl LiveSttSession {
    /// Wait for the worker and return its live transcript for saving (ADR-0048): every committed
    /// line plus the unfinished tail last shown.
    pub fn finish(self) -> Vec<SavedLiveCaption> {
        let _ = self.handle.join();
        let archive = std::mem::take(&mut *lock_archive(&self.archive));
        archive.into_rows()
    }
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

/// A capture buffer and how far the worker has read it.
struct Source {
    track: CaptionTrack,
    buffer: Arc<SharedPcm>,
    rate: u32,
    channels: u16,
    consumed: u64,
}

impl Source {
    fn new(track: CaptionTrack, buffer: Arc<SharedPcm>, rate: u32, channels: u16) -> Self {
        Self {
            track,
            buffer,
            rate,
            channels,
            consumed: 0,
        }
    }

    /// Only the unread audio, as 16 kHz mono, and when it begins in the track. When spool flushing
    /// passed the worker, it begins later than the last audio ended.
    fn take_new(&mut self) -> Option<(Vec<f32>, u64)> {
        let (end, samples, _) = self.buffer.snapshot_from(self.consumed);
        self.consumed = end;
        if samples.is_empty() {
            return None;
        }
        let frames = (end - samples.len() as u64) / u64::from(self.channels.max(1));
        let start_ms = frames * 1000 / u64::from(self.rate.max(1));
        let pcm = to_playback_mono(samples, self.channels, self.rate, TARGET_RATE);
        Some((pcm, start_ms))
    }
}

/// How much later the microphone started, measured as for the final transcript (Issue #65).
fn mic_offset_ms(sources: &[Source]) -> Option<i64> {
    let started = |track| {
        let source = sources.iter().find(|source| source.track == track)?;
        source.buffer.first_push_at()
    };
    let (mic, system) = (started(CaptionTrack::Mic)?, started(CaptionTrack::System)?);
    let later = mic.saturating_duration_since(system).as_millis() as i64;
    let earlier = system.saturating_duration_since(mic).as_millis() as i64;
    Some(later - earlier)
}

/// What shows that somebody is there: the captions, and the number of the pause.
#[derive(Default, PartialEq)]
struct Signs(Vec<(u64, String)>, u32);

/// How long nobody has talked, judged by the captions.
struct Silence {
    since: Instant,
    last: Signs,
    reminded: bool,
}

impl Silence {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            last: Signs::default(),
            reminded: false,
        }
    }

    /// True once in each long silence. `sure` is false when words may have been missed or left out.
    fn is_long(&mut self, now: Instant, signs: Signs, sure: bool) -> bool {
        if signs != self.last {
            *self = Self {
                last: signs,
                ..Self::new(now)
            };
        } else if !sure {
            self.since = now;
        }
        let remind = !self.reminded && now.duration_since(self.since) >= NOBODY_TALKS;
        self.reminded |= remind;
        remind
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

/// Give the captions the new samples of all tracks.
fn read_new(sources: &mut [Source], captions: &mut LiveCaptions) {
    for source in sources.iter_mut() {
        if let Some((pcm, start_ms)) = source.take_new() {
            captions.push(source.track, &pcm, start_ms);
        }
    }
    if let Some(offset) = mic_offset_ms(sources) {
        captions.set_mic_offset_ms(offset);
    }
}

fn payload(session: &str, captions: &LiveCaptions) -> LivePayload {
    let lines = captions.lines().into_iter().map(|line| LiveLine {
        start_ms: captions.start_in_recording_ms(&line),
        id: line.id,
        text: line.text,
        committed: line.committed,
        language: line.language,
        track: line.track,
    });
    LivePayload {
        session_id: session.to_owned(),
        lines: lines.collect(),
    }
}

/// Keep the saved lines equal to what the screen shows, under the same caption IDs. `done` are the
/// lines that became final in this turn.
fn save(
    archive: &Mutex<LiveCaptionArchive>,
    done: &[mojiroku_core::live::LiveLine],
    captions: &LiveCaptions,
) {
    let mut archive = lock_archive(archive);
    for line in done {
        archive.commit(line.to_saved());
    }
    let tail = captions.provisional();
    archive.set_tail(tail.iter().map(|line| line.to_saved()));
}

/// After a stop the screen may already show the next recording, so nothing is sent any more.
fn emit<R: tauri::Runtime>(
    app: &AppHandle<R>,
    session: &str,
    captions: &LiveCaptions,
    stop: &AtomicBool,
) {
    if !stop.load(Ordering::Relaxed) {
        let _ = app.emit("meeting://live", payload(session, captions));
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
    nobody_talks: &dyn Fn(),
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
    let Some(load_permit) = crate::commands::wait_for_live_job(stop) else {
        return;
    };
    let engine = WhisperStt::load(&whisper_path, vad)
        .map(|engine| engine.with_terms(terms).for_live_captions());
    let engine = match engine {
        // Quiet audio may go on only if a VAD failure cannot decode raw audio.
        Ok(e) if vad_available => e.with_required_vad(),
        Ok(e) => e,
        Err(_) => return,
    };

    drop(load_permit);

    let mut captions = LiveCaptions::new(mic.is_some(), system.is_some());
    let mut sources = Vec::new();
    if let Some((buffer, rate)) = system {
        // System audio is already mono.
        sources.push(Source::new(CaptionTrack::System, buffer, rate, 1));
    }
    if let Some((buffer, rate, channels)) = mic {
        sources.push(Source::new(CaptionTrack::Mic, buffer, rate, channels));
    }
    emit(app, session, &captions, stop);

    let mut silence = Silence::new(Instant::now());
    let mut sure = true;
    while !stop.load(Ordering::Relaxed) {
        let t0 = Instant::now();
        // A pause has a reminder of its own.
        sure &= !sources.iter().any(|source| source.buffer.is_paused());
        let lines = captions.lines().into_iter();
        let lines = lines.map(|line| (line.id, line.text)).collect();
        // The tracks are paused together.
        let pause = sources.first().map_or(0, |s| s.buffer.pause_number());
        if silence.is_long(t0, Signs(lines, pause), sure) {
            nobody_talks();
        }
        sure = true;

        read_new(&mut sources, &mut captions);
        if captions.waiting().is_empty() {
            sleep_remainder(t0, stop);
            continue;
        }

        // Wait for other heavy work to avoid memory spikes on 16 GB machines.
        let Some(permit) = crate::commands::wait_for_live_job(stop) else {
            break;
        };
        sure = t0.elapsed() < HEARS_ALL;
        // What was said during the wait belongs to this turn.
        read_new(&mut sources, &mut captions);
        captions.forget_old_audio();

        // Transcribe one track after the other and show each as soon as it is there.
        for track in captions.waiting() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let language = crate::meeting_language::current(language);
            match captions.advance(track, &engine, language.as_deref()) {
                Ok(done) => save(archive, &done, &captions),
                // Skip this preview. The audio stays for the next try.
                Err(_) => {
                    sure = false;
                    continue;
                }
            }
            emit(app, session, &captions, stop);
        }
        drop(permit);

        sleep_remainder(t0, stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_translator::Translator;

    /// What the screen does with the captions while translation is on (`liveTranslationQueue.ts`).
    #[derive(Default)]
    struct Screen {
        /// The ID, the text and whether it is final.
        lines: Vec<(u64, String, bool)>,
        /// When each text came, and when its translation came.
        texts: std::collections::HashMap<(u64, String), (Instant, Option<Instant>)>,
        /// The texts that had their turn.
        tried: std::collections::HashSet<(u64, String)>,
        closed: bool,
    }

    impl Screen {
        fn show(&mut self, lines: Vec<(u64, String, bool)>) {
            for (id, text, _) in &lines {
                let key = (*id, text.clone());
                self.texts.entry(key).or_insert((Instant::now(), None));
            }
            self.lines = lines;
        }

        /// Final captions first, and among them the newest.
        fn waiting(&self) -> Vec<(u64, String)> {
            let mut lines: Vec<_> = self.lines.iter().rev().collect();
            lines.sort_by_key(|(_, _, committed)| !committed);
            let keys = lines.into_iter().map(|(id, text, _)| (*id, text.clone()));
            keys.filter(|key| !self.tried.contains(key)).collect()
        }
    }

    #[test]
    fn a_long_silence_is_noticed_once() {
        let start = Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);
        let said = |text: &str| Signs(vec![(2, text.to_string())], 0);
        let mut silence = Silence::new(start);
        assert!(!silence.is_long(at(14), said("では始めます"), true));
        assert!(!silence.is_long(at(28), said("では始めます"), true));
        assert!(silence.is_long(at(29), said("では始めます"), true));
        assert!(!silence.is_long(at(60), said("では始めます"), true));
        // Somebody talks again, and the next silence counts from there.
        assert!(!silence.is_long(at(61), said("戻りました"), true));
        // Paused, or the captions could not follow.
        assert!(!silence.is_long(at(75), said("戻りました"), false));
        assert!(!silence.is_long(at(89), said("戻りました"), true));
        assert!(silence.is_long(at(90), said("戻りました"), true));
        // Not again when the captions fall behind in the same silence.
        assert!(!silence.is_long(at(91), said("戻りました"), false));
        assert!(!silence.is_long(at(120), said("戻りました"), true));
        // A pause is a sign too, however short it was.
        let resumed = || Signs(said("戻りました").0, 2);
        assert!(!silence.is_long(at(121), resumed(), true));
        assert!(!silence.is_long(at(135), resumed(), true));
        assert!(silence.is_long(at(136), resumed(), true));
        // Nobody talked from the start.
        assert!(Silence::new(start).is_long(at(15), Signs::default(), true));
    }

    /// Replay a two-track conversation at capture speed, with the real worker and, if a translation
    /// model is given, the real sidecar in the same ML slot. `eval/stt/live.py` makes the
    /// conversation and scores the output, which is local only.
    #[test]
    #[ignore = "requires MOJIROKU_LIVE_MIC, SYSTEM, MODELS, LANGUAGE and OUTPUT; SIDECAR and TRANSLATION_MODEL are optional"]
    fn replay_a_conversation() {
        use tauri::Listener;
        use tauri_plugin_shell::ShellExt;
        let env = |name: &str| std::env::var(format!("MOJIROKU_LIVE_{name}"));
        let track = |name: &str| {
            mojiroku_core::audio::decode_to_pcm16k_mono(env(name).expect(name)).unwrap()
        };
        let audio = [track("MIC"), track("SYSTEM")];
        let models = std::path::PathBuf::from(env("MODELS").unwrap());
        let language = env("LANGUAGE").unwrap();
        let target = if language == "ja" { "en" } else { "ja" };
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_shell::init())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let spoken = crate::meeting_language::MeetingLanguageState::default();
        crate::meeting_language::begin(&spoken, &language);

        let started = Instant::now();
        let screen = Arc::new(Mutex::new(Screen::default()));
        let snapshots = Arc::new(Mutex::new(Vec::new()));
        let (shown, kept) = (Arc::clone(&screen), Arc::clone(&snapshots));
        app.listen("meeting://live", move |event| {
            let ms = started.elapsed().as_millis() as u64;
            let mut value: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
            let lines = value["lines"].take();
            let texts = lines.as_array().unwrap().iter();
            let texts = texts.map(|l| {
                (
                    l["id"].as_u64().unwrap(),
                    l["text"].as_str().unwrap().into(),
                    l["committed"].as_bool().unwrap(),
                )
            });
            shown.lock().unwrap().show(texts.collect());
            let snapshot = serde_json::json!({"ms": ms, "lines": lines});
            kept.lock().unwrap().push(snapshot);
        });

        let translator = env("TRANSLATION_MODEL").ok().map(|model| {
            let (app, sidecar) = (app.handle().clone(), env("SIDECAR").unwrap());
            let screen = Arc::clone(&screen);
            std::thread::spawn(move || {
                let start = || {
                    let arguments = Translator::arguments(model.as_ref(), target);
                    Translator::start(app.shell().command(&sidecar).args(arguments))
                };
                let state = crate::live_translation::LiveTranslationState::default();
                let mut turns = Vec::new();
                tauri::async_runtime::block_on(async {
                    while !screen.lock().unwrap().closed {
                        if screen.lock().unwrap().waiting().is_empty() {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                            continue;
                        }
                        let permit = crate::commands::acquire_heavy_job_permit().await;
                        let mut lines = screen.lock().unwrap().waiting();
                        lines.truncate(crate::live_translation::MAX_CAPTIONS);
                        let texts: Vec<&str> = lines.iter().map(|(_, text)| &**text).collect();
                        let began = Instant::now();
                        let on_answer = |index: usize, text: Option<String>| {
                            let done = text.map(|_| Instant::now());
                            let mut screen = screen.lock().unwrap();
                            screen.texts.get_mut(&lines[index]).unwrap().1 = done;
                        };
                        let cancel = Default::default();
                        let result = state.turn(0, start, &texts, &cancel, on_answer).await;
                        drop(permit);
                        turns.push(serde_json::json!({
                            "lines": lines.len(), "ms": began.elapsed().as_millis() as u64,
                            "failed": result.is_err(),
                        }));
                        // The app tries a caption that failed again only when the user asks for it.
                        screen.lock().unwrap().tried.extend(lines);
                    }
                    state.unload_if(|_, _| true).await;
                });
                turns
            })
        });

        let buffers = [Arc::new(SharedPcm::new()), Arc::new(SharedPcm::new())];
        let stop = Arc::new(AtomicBool::new(false));
        let archive = Arc::new(Mutex::new(LiveCaptionArchive::new()));
        let worker = {
            let (app, stop) = (app.handle().clone(), Arc::clone(&stop));
            let archive = Arc::clone(&archive);
            let [mic, system] = buffers.clone();
            std::thread::spawn(move || {
                run_worker(
                    &app,
                    "replay",
                    &models,
                    Some((mic, TARGET_RATE, 1)),
                    Some((system, TARGET_RATE)),
                    &spoken.0,
                    &[],
                    &stop,
                    &archive,
                    &|| {},
                )
            })
        };
        const STEP: usize = TARGET_RATE as usize / 10;
        let steps = audio[0].len().max(audio[1].len()).div_ceil(STEP);
        for step in 0..steps {
            // A sound arrives when it has been heard to its end.
            let due = started + Duration::from_millis((step as u64 + 1) * 100);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            for (pcm, buffer) in audio.iter().zip(&buffers) {
                let end = pcm.len().min((step + 1) * STEP);
                buffer.push(&pcm[(step * STEP).min(end)..end]);
                // The same bounded memory as in a recording.
                buffer.take_flush_chunk(30 * TARGET_RATE as usize);
            }
        }
        stop.store(true, Ordering::Relaxed);
        worker.join().unwrap();
        screen.lock().unwrap().closed = true;
        // The run that was active at the end is saved but no longer sent to the screen.
        let saved = std::mem::take(&mut *archive.lock().unwrap()).into_rows();
        let lines = saved.into_iter().map(|line| {
            serde_json::json!({
                "id": line.caption_id, "text": line.text, "committed": line.committed,
                "track": line.track, "start_ms": line.start_ms, "end_ms": line.end_ms,
            })
        });
        let last = serde_json::json!({
            "ms": started.elapsed().as_millis() as u64, "lines": lines.collect::<Vec<_>>(),
        });
        snapshots.lock().unwrap().push(last);
        let turns = translator.map(|thread| thread.join().unwrap());
        let texts = std::mem::take(&mut screen.lock().unwrap().texts);
        let translations = texts.into_iter().map(|((id, text), (came, translated))| {
            let ms = translated.map(|at| at.duration_since(came).as_millis() as u64);
            serde_json::json!({"id": id, "text": text, "ms": ms})
        });
        let output = serde_json::json!({
            "snapshots": *snapshots.lock().unwrap(),
            "translations": turns.is_some().then(|| translations.collect::<Vec<_>>()),
            "turns": turns,
        });
        std::fs::write(env("OUTPUT").unwrap(), output.to_string()).unwrap();
        assert!(!screen.lock().unwrap().lines.is_empty(), "no captions");
    }

    #[test]
    fn a_line_tells_the_screen_whose_voice_it_is_and_when() {
        struct Fake;
        impl mojiroku_core::live::LiveStt for Fake {
            fn speech(&self, _: &[f32]) -> mojiroku_core::Result<Vec<(u64, u64)>> {
                Ok(vec![(0, 1_000)])
            }
            fn transcribe(
                &self,
                _: &[f32],
                _: Option<&str>,
            ) -> mojiroku_core::Result<Vec<mojiroku_core::Segment>> {
                Ok(vec![mojiroku_core::Segment {
                    idx: 0,
                    start_ms: 200,
                    end_ms: 900,
                    text: "Hello.".into(),
                    speaker_id: None,
                }])
            }
        }
        let mut captions = LiveCaptions::new(true, true);
        captions.set_mic_offset_ms(300);
        captions.push(CaptionTrack::Mic, &vec![0.1; 4 * 16_000], 0);
        captions
            .advance(CaptionTrack::Mic, &Fake, Some("en"))
            .unwrap();
        let shown = serde_json::to_value(payload("one", &captions)).unwrap();
        assert_eq!(
            shown,
            serde_json::json!({"session_id": "one", "lines": [{
                "id": 1, "text": "Hello.", "committed": true, "language": "en",
                "track": "mic", "start_ms": 500,
            }]})
        );
    }

    #[test]
    fn saved_captions_keep_every_line_under_the_ids_the_screen_saw() {
        /// The first half of what it hears is final, the second can still change.
        struct Fake(std::cell::Cell<usize>);
        impl mojiroku_core::live::LiveStt for Fake {
            fn speech(&self, pcm: &[f32]) -> mojiroku_core::Result<Vec<(u64, u64)>> {
                let heard = pcm.iter().any(|sample| *sample != 0.0);
                Ok(heard
                    .then_some((0, pcm.len() as u64 / 16))
                    .into_iter()
                    .collect())
            }
            fn transcribe(
                &self,
                pcm: &[f32],
                _: Option<&str>,
            ) -> mojiroku_core::Result<Vec<mojiroku_core::Segment>> {
                let run = self.0.replace(self.0.get() + 1);
                let half = pcm.len() as u64 / 32;
                let line = |n: u64| mojiroku_core::Segment {
                    idx: 0,
                    start_ms: n * half,
                    end_ms: (n + 1) * half,
                    text: format!("run {run}, line {n}"),
                    speaker_id: None,
                };
                Ok(vec![line(0), line(1)])
            }
        }
        const TURN: usize = 3_500 * 16;
        let stt = Fake(Default::default());
        let archive = Mutex::new(LiveCaptionArchive::new());
        let mut captions = LiveCaptions::new(true, true);
        let mut seen = std::collections::BTreeMap::new();
        for turn in 0..200 {
            // The two sides take turns, two at a time.
            for (track, talks) in [
                (CaptionTrack::System, turn % 4 < 2),
                (CaptionTrack::Mic, turn % 4 >= 2),
            ] {
                let level = if talks { 0.1 } else { 0.0 };
                captions.push(track, &vec![level; TURN], turn * 3_500);
            }
            for track in captions.waiting() {
                let done = captions.advance(track, &stt, None).unwrap();
                save(&archive, &done, &captions);
                // An open line can still go away. At the end only those on the screen count.
                seen.retain(|_, (_, committed)| *committed);
                for line in payload("one", &captions).lines {
                    seen.insert(line.id, (line.text, line.committed));
                }
            }
        }
        // More than the screen shows at once.
        assert!(seen.len() > 100, "{}", seen.len());
        assert!(seen.values().any(|(_, committed)| !committed));
        let rows = archive.into_inner().unwrap().into_rows().into_iter();
        let saved = rows.map(|row| (row.caption_id as u64, (row.text, row.committed)));
        assert_eq!(saved.collect::<std::collections::BTreeMap<_, _>>(), seen);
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
    fn new_audio_comes_once_and_keeps_its_time() {
        // Stereo at 32 kHz: 64 samples are one millisecond.
        let buffer = Arc::new(SharedPcm::new());
        let mut source = Source::new(CaptionTrack::Mic, buffer.clone(), 32_000, 2);
        assert!(source.take_new().is_none());
        buffer.push(&[0.5; 640]);
        let (pcm, start_ms) = source.take_new().unwrap();
        assert_eq!((pcm.len(), start_ms), (160, 0));
        // Flushing audio that was already read skips nothing.
        buffer.take_flush_chunk(0);
        buffer.push(&[0.5; 640]);
        assert_eq!(source.take_new().unwrap().1, 10);
        // Flushing passed the worker: 20 ms are missing.
        buffer.push(&[0.5; 1280]);
        buffer.take_flush_chunk(0);
        buffer.push(&[0.5; 640]);
        let (pcm, start_ms) = source.take_new().unwrap();
        assert_eq!((pcm.len(), start_ms), (160, 40));
        assert!(source.take_new().is_none());
    }

    #[test]
    fn the_offset_needs_both_tracks() {
        let (mic, system) = (Arc::new(SharedPcm::new()), Arc::new(SharedPcm::new()));
        let sources = [
            Source::new(CaptionTrack::System, system.clone(), 48_000, 1),
            Source::new(CaptionTrack::Mic, mic.clone(), 48_000, 1),
        ];
        system.push(&[0.0]);
        assert_eq!(mic_offset_ms(&sources), None);
        std::thread::sleep(Duration::from_millis(20));
        mic.push(&[0.0]);
        assert!(mic_offset_ms(&sources).unwrap() >= 20);
        assert!(mic_offset_ms(&sources[..1]).is_none());
    }
}
