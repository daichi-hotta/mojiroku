//! Playback, microphone and dual-track meeting recording commands.
//!
//! Stream captured PCM to disk (ADR-0023).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::audio_storage::{track, Track};
use super::*;
use crate::jobs::JobQueue;
use crate::meeting_language::MeetingLanguageState;
use crate::{live_stt, mic, system_audio};
use mojiroku_core::store::{validate_live_translations, SavedLiveCaption, SavedLiveTranslation};
use tauri::State;

/// Folder in recordings/ for the sound of a running recording. A version with the old bundle ID can
/// start next to this one and deletes its own folder there, `.spool` (ADR-0079).
pub(crate) const SPOOL_DIR: &str = ".recording-now";

fn resolve_spool_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = resolve_recordings_dir(app)?.join(SPOOL_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Return the absolute playback path for a recording ID.
#[tauri::command]
pub(crate) fn recording_audio_src(app: AppHandle, id: String) -> Result<Option<String>, String> {
    let file = single_audio_file(&resolve_recordings_dir(&app)?, &id)?;
    Ok(file.map(|p| p.to_string_lossy().to_string()))
}

/// What a recording can export as WAV (Issue #192), from the files that are still on disk.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AudioExports {
    /// A meeting offers `mixed` (only when both tracks were kept; aligned by `mic_offset_ms`)
    /// plus each kept track; a mic recording or an imported WAV offers `recording`.
    kinds: Vec<&'static str>,
    /// The audio is kept but in another format (an imported mp3 or m4a), which this export
    /// does not convert. False with empty `kinds` = the audio was not kept.
    not_wav: bool,
    /// A passage can be taken out (ADR-0095): what is kept is WAV or FLAC with 16 bits, or no audio at all.
    can_cut: bool,
}

/// The single-file audio `<id>.<ext>` that playback uses (`recording_audio_src`), if any.
/// A folder that cannot be read is an error, not a recording without audio.
fn single_audio_file(rec_dir: &Path, id: &str) -> Result<Option<PathBuf>, String> {
    Ok(super::audio_storage::entries(rec_dir)?
        .into_iter()
        .map(|e| e.path())
        .find(|p| p.is_file() && p.file_stem().and_then(|s| s.to_str()) == Some(id)))
}

fn audio_exports(rec_dir: &Path, id: &str) -> Result<AudioExports, String> {
    let has = |which| track(rec_dir, id, which).is_some();
    let (mic, system) = (has(Track::Mic), has(Track::System));
    if mic || system {
        let mut kinds = Vec::new();
        if mic && system {
            kinds.push("mixed");
        }
        if mic {
            kinds.push("mic");
        }
        if system {
            kinds.push("system");
        }
        return Ok(AudioExports {
            kinds,
            not_wav: false,
            can_cut: true,
        });
    }
    let Some(file) = single_audio_file(rec_dir, id)? else {
        return Ok(AudioExports {
            kinds: Vec::new(),
            not_wav: false,
            // The lines can go without it.
            can_cut: true,
        });
    };
    let wav = file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    Ok(AudioExports {
        kinds: if wav { vec!["recording"] } else { Vec::new() },
        not_wav: !wav,
        can_cut: mojiroku_core::audio::flac::Pcm16Reader::open(&file).is_ok(),
    })
}

#[tauri::command]
pub(crate) fn recording_audio_exports(app: AppHandle, id: String) -> Result<AudioExports, String> {
    // The id becomes part of a path: refuse anything but a recording UUID (as delete_recording).
    if !super::history::is_recording_id(&id) {
        return Err("error.recording.not_found".into());
    }
    let rec_dir = resolve_recordings_dir(&app)?;
    audio_exports(&rec_dir, &id)
}

/// Write a recording's audio to a WAV file the user picks (Issue #192). As with
/// `export_text_file`, the save dialog opens on the Rust side, so the webview never names a
/// path. `kind` is one of `recording_audio_exports`. Cancel = Ok(false). The write (a long
/// meeting's mix can take a while) runs in `spawn_blocking`, as the playback mix does.
#[tauri::command]
pub(crate) async fn export_recording_audio(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    id: String,
    kind: String,
    default_name: String,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    if !super::history::is_recording_id(&id) {
        return Err("error.recording.not_found".into());
    }
    let rec_dir = resolve_recordings_dir(&app)?;
    if !audio_exports(&rec_dir, &id)?
        .kinds
        .iter()
        .any(|k| *k == kind)
    {
        return Err("error.recording.audio_missing".into());
    }
    let offset = store
        .get_mic_offset_ms(&id)
        .map_err(|e| e.to_string())?
        .unwrap_or(0);
    let picked = app
        .dialog()
        .file()
        .set_file_name(&default_name)
        .add_filter("WAV", &["wav"])
        .blocking_save_file();
    let Some(path) = picked else {
        return Ok(false);
    };
    let dest = path.into_path().map_err(|e| e.to_string())?;
    // The dialog can stay open for a long time: the recording may have been deleted meanwhile.
    if !audio_exports(&rec_dir, &id)?
        .kinds
        .iter()
        .any(|k| *k == kind)
    {
        return Err("error.recording.audio_missing".into());
    }
    let app_dir = resolve_app_data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        write_export(&app_dir, &dest, |tmp| {
            let sources = || export_sources(&rec_dir, &id, &kind);
            with_sources(sources, |sources| write_sources(sources, tmp, offset))
        })
    })
    .await
    .map_err(|e| format!("error.recording.audio_write: {e}"))??;
    Ok(true)
}

fn export_sources(rec_dir: &Path, id: &str, kind: &str) -> Result<Vec<PathBuf>, String> {
    let mic = track(rec_dir, id, Track::Mic);
    let system = track(rec_dir, id, Track::System);
    Ok(match kind {
        // One track alone is no mix.
        "mixed" => match (mic, system) {
            (Some(mic), Some(system)) => vec![mic, system],
            _ => vec![],
        },
        "mic" => mic.into_iter().collect(),
        "system" => system.into_iter().collect(),
        _ => single_audio_file(rec_dir, id)?.into_iter().collect(),
    })
}

/// A FLAC file can take the place of a track between the look and the read (ADR-0090). Then the
/// files have other names, and `write` runs again with those. It also runs again when a passage was
/// silenced meanwhile (ADR-0095), or the new file would still have the words.
fn with_sources(
    find: impl Fn() -> Result<Vec<PathBuf>, String>,
    write: impl Fn(&[PathBuf]) -> Result<(), String>,
) -> Result<(), String> {
    let find = || {
        let counted = |file: PathBuf| (mojiroku_core::audio::silence::changes(&file), file);
        Ok::<_, String>(find()?.into_iter().map(counted).collect::<Vec<_>>())
    };
    let mut sources = find()?;
    loop {
        let paths: Vec<_> = sources.iter().map(|(_, file)| file.clone()).collect();
        let written = write(&paths);
        let now = find()?;
        let silenced =
            |(n, file): &(u64, PathBuf)| mojiroku_core::audio::silence::changes(file) != *n;
        // What was written stays good when the audio was only deleted since.
        if now == sources || (written.is_ok() && now.is_empty() && !sources.iter().any(silenced)) {
            return written;
        }
        sources = now;
    }
}

fn write_sources(sources: &[PathBuf], tmp: &Path, offset: i64) -> Result<(), String> {
    let failed = |e: String| format!("error.recording.audio_write: {e}");
    match sources {
        [mic, system] => {
            crate::audio::mix::write_mixed_wav(Some(mic), Some(system), tmp, 48_000, offset)
                .map_err(failed)
        }
        [track] if track.extension().is_some_and(|e| e == "flac") => {
            mojiroku_core::audio::flac::write_wav(track, tmp).map_err(|e| failed(e.to_string()))
        }
        [src] => std::fs::copy(src, tmp)
            .map(|_| ())
            .map_err(|e| failed(e.to_string())),
        _ => Err("error.recording.audio_missing".into()),
    }
}

/// Whether `folder` is the app data folder or in it. Compared lowercased, since APFS is
/// case-insensitive.
pub(super) fn is_in_app_data(app_dir: &Path, folder: &Path) -> bool {
    let lower = |p: PathBuf| PathBuf::from(p.to_string_lossy().to_lowercase());
    match (folder.canonicalize(), app_dir.canonicalize()) {
        (Ok(folder), Ok(app_dir)) => lower(folder).starts_with(lower(app_dir)),
        _ => false,
    }
}

/// Write an export to a temp file beside `dest`, then rename it into place, so a failure
/// partway leaves a file the user chose to replace intact. A `dest` inside the app data folder
/// is refused: it could replace any recording's audio, the database or the settings.
pub(super) fn write_export(
    app_dir: &Path,
    dest: &Path,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if dest.parent().is_some_and(|d| is_in_app_data(app_dir, d)) {
        return Err("error.recording.export_into_app_data".into());
    }
    if dest.file_name().is_none() {
        return Err("error.recording.audio_write".into());
    }
    // Short and unique: a long chosen name plus a suffix could pass the 255-byte limit, and
    // two exports to the same place must not share a temp file.
    let tmp = dest.with_file_name(format!(".mojiroku-export-{}.tmp", uuid::Uuid::new_v4()));
    let result = write(&tmp).and_then(|()| {
        std::fs::rename(&tmp, dest).map_err(|e| format!("error.recording.audio_write: {e}"))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Show live captions of the running recording. The recording goes on when that fails.
/// Start with the configured language (Japanese on read failure). The recording can switch
/// languages later via set_meeting_language (Issue #365).
fn start_live_captions(
    app: &AppHandle,
    live: &live_stt::LiveSttState,
    language: &MeetingLanguageState,
    mic: Option<live_stt::MicHandle>,
    system: Option<live_stt::SystemHandle>,
) {
    let cfg = load_settings(app).unwrap_or_default();
    crate::meeting_language::begin(language, cfg.effective_transcribe_language());
    if let Ok(models_dir) = resolve_models_dir(app) {
        live_stt::start(
            live,
            app.clone(),
            models_dir,
            mic,
            system,
            std::sync::Arc::clone(&language.0),
            cfg.dictionary,
        );
    }
}

/// Wait for the live worker and return its captions for saving. A run of Whisper that has begun
/// takes seconds, so the audio must be out of the spool folder first: the next start empties that
/// folder. The worker already keeps the captions within the stored limits. If they still do not
/// validate, save the recording without them rather than lose it.
fn take_live_captions(session: Option<live_stt::LiveSttSession>) -> Vec<SavedLiveCaption> {
    let captions = session.map_or_else(Vec::new, live_stt::LiveSttSession::finish);
    match mojiroku_core::store::validate_live_captions(&captions) {
        Ok(()) => captions,
        Err(e) => {
            eprintln!("live transcript not saved (recording is saved): {e}");
            Vec::new()
        }
    }
}

/// Start mic capture and stream PCM to a temporary WAV.
#[tauri::command]
pub(crate) fn start_mic_recording(
    app: AppHandle,
    mic: State<'_, mic::MicState>,
    sys: State<'_, system_audio::SystemAudioState>,
    live: State<'_, live_stt::LiveSttState>,
    language: State<'_, MeetingLanguageState>,
) -> Result<(), String> {
    // A meeting without the microphone would lose its live captions to this recording.
    if system_audio::live_handle(&sys).is_some() {
        return Err("error.mic.busy".into());
    }
    let spool = resolve_spool_dir(&app)?.join(format!("{}-mic.wav", uuid::Uuid::new_v4()));
    mic::start(&mic, spool)?;
    start_live_captions(&app, &live, &language, mic::live_handle(&mic), None);
    Ok(())
}

/// Stop and discard mic audio without saving (Issue #113).
#[tauri::command]
pub(crate) async fn cancel_mic_recording(
    mic: State<'_, mic::MicState>,
    live: State<'_, live_stt::LiveSttState>,
    language: State<'_, MeetingLanguageState>,
) -> Result<(), String> {
    // The worker may still be in a run of Whisper. Nobody needs its captions, so it ends on its own.
    drop(live_stt::detach(&live));
    crate::meeting_language::take(&language);
    let info = mic::stop(&mic)?;
    // If deletion fails, report that capture stopped but audio may remain.
    match std::fs::remove_file(&info.spool_path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("error.recording.discard_failed: {e}")),
    }
}

/// Peak input amplitude since the previous call, from zero to one.
#[derive(serde::Serialize)]
pub(crate) struct RecordingLevels {
    mic: Option<f32>,
    system: Option<f32>,
    /// The recording misses the sound of the computer, because an output device did not open.
    system_lost: bool,
}

#[tauri::command]
pub(crate) fn recording_levels(
    mic: State<'_, mic::MicState>,
    sys: State<'_, system_audio::SystemAudioState>,
) -> RecordingLevels {
    RecordingLevels {
        mic: mic::live_handle(&mic).map(|(pcm, _, _)| pcm.take_peak()),
        system: system_audio::live_handle(&sys).map(|(pcm, _)| pcm.take_peak()),
        system_lost: system_audio::output_lost(&sys),
    }
}

/// How long the running recording is by now, in ms. The clock goes on while the computer sleeps, its
/// sound does not.
#[tauri::command]
pub(crate) fn recording_position(
    mic: State<'_, mic::MicState>,
    sys: State<'_, system_audio::SystemAudioState>,
) -> Result<u64, String> {
    let mic = mic::live_handle(&mic).map(|(pcm, rate, channels)| {
        let ms = mic::duration_ms(pcm.len_so_far() as usize, channels, rate);
        (pcm.first_push_at(), ms)
    });
    let sys = system_audio::live_handle(&sys).map(|(pcm, rate)| {
        (
            pcm.first_push_at(),
            mic::duration_ms(pcm.len_so_far() as usize, 1, rate),
        )
    });
    position_ms(mic, sys).ok_or_else(|| "error.meeting.not_running".into())
}

/// Each track: when its first sound came, and how long it is. The recording begins with the first one.
fn position_ms(
    mic: Option<(Option<std::time::Instant>, u64)>,
    sys: Option<(Option<std::time::Instant>, u64)>,
) -> Option<u64> {
    let tracks = [mic, sys];
    let begin = tracks
        .iter()
        .flatten()
        .filter_map(|(first, _)| *first)
        .min();
    tracks
        .iter()
        .flatten()
        .map(|(first, ms)| match (first, begin) {
            (Some(first), Some(begin)) => ms + (*first - begin).as_millis() as u64,
            _ => 0,
        })
        .max()
}

/// Remind of a pause this often. A forgotten one loses the rest of a meeting.
const PAUSE_REMINDER: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Leave out the sound of the running recording, or take it in again (ADR-0091).
#[tauri::command]
pub(crate) fn pause_recording(
    app: AppHandle,
    mic: State<'_, mic::MicState>,
    sys: State<'_, system_audio::SystemAudioState>,
    paused: bool,
) -> Result<(), String> {
    let tracks: Vec<_> = mic::live_handle(&mic)
        .map(|(pcm, _, _)| pcm)
        .into_iter()
        .chain(system_audio::live_handle(&sys).map(|(pcm, _)| pcm))
        .collect();
    let Some(first) = tracks.first().cloned() else {
        return Err("error.meeting.not_running".into());
    };
    let was_paused = first.is_paused();
    for pcm in &tracks {
        pcm.set_paused(paused);
    }
    if paused && !was_paused {
        let pause = first.pause_number();
        // Only while the recording goes on. After Stop nobody else holds its sound.
        let pcm = std::sync::Arc::downgrade(&first);
        drop((first, tracks));
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(PAUSE_REMINDER).await;
                match pcm.upgrade() {
                    Some(pcm) if pcm.is_paused() && pcm.pause_number() == pause => remind(
                        &app,
                        [
                            "録音は一時停止したままです",
                            "いまの音は録音されていません。mojiroku で再開できます。",
                        ],
                        [
                            "The recording is still paused",
                            "Nothing is being recorded. Resume it in mojiroku.",
                        ],
                    ),
                    _ => return,
                }
            }
        });
    }
    Ok(())
}

/// For a recording that somebody forgot to stop.
pub(crate) fn remind_that_nobody_talks(app: &AppHandle) {
    remind(
        app,
        [
            "録音したままになっていませんか？",
            "15分ほど話し声がありません。録音は続いています。",
        ],
        [
            "Still recording",
            "Nobody has talked for about 15 minutes. The recording goes on.",
        ],
    );
}

/// Show a notification with a title and a text.
fn remind(app: &AppHandle, ja: [&str; 2], en: [&str; 2]) {
    use tauri_plugin_notification::NotificationExt;
    let settings = load_settings(app).unwrap_or_default();
    let [title, body] = match settings.effective_language() {
        "en" => en,
        _ => ja,
    };
    // Shown only with permission.
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Stop mic capture and rename the finalized WAV.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn stop_mic_recording(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    mic: State<'_, mic::MicState>,
    live: State<'_, live_stt::LiveSttState>,
    queue: State<'_, JobQueue>,
    language: State<'_, MeetingLanguageState>,
    diarize: bool,
    // Optional title from calendar preparation.
    title: Option<String>,
    translations: Option<Vec<SavedLiveTranslation>>,
    // Save audio only and skip enqueueing when true.
    record_only: bool,
    // Who took part (Issue #489). A list the store refuses is dropped, not an error.
    participants: Option<Vec<String>>,
    // What the user wrote during the recording (Issue #644).
    note: Option<String>,
) -> Result<StartJobResult, String> {
    let translations = translations.unwrap_or_default();
    validate_live_translations(&translations)
        .map_err(|e| format!("translation.history_invalid: {e}"))?;

    // 1. Stop and finalize the temporary WAV, then tell the live worker to stop.
    let _saving = crate::saving::begin();
    let info = mic::stop(&mic);
    // The time of Stop; the header derives the start as created_at - duration_ms (Issue #469).
    let stopped_at = chrono::Utc::now().to_rfc3339();
    let live_captions = live_stt::detach(&live);
    let switches = crate::meeting_language::take(&language);
    let info = info?;
    if info.samples_written == 0 {
        let _ = std::fs::remove_file(&info.spool_path);
        return Err("error.recording.empty".into());
    }
    if let Some(e) = &info.spool_error {
        eprintln!("マイク録音の書き出しで一部エラー（部分保存で続行）: {e}");
    }
    let duration_ms = mic::duration_ms(
        info.samples_written as usize,
        info.channels,
        info.sample_rate,
    );
    let sample_rate = info.sample_rate;

    // 2. Rename to recordings/<id>.wav.
    //    Persist audio before responding (ADR-0023).
    let id = uuid::Uuid::new_v4().to_string();
    let rec_dir = resolve_recordings_dir(&app)?;
    std::fs::create_dir_all(&rec_dir).map_err(|e| e.to_string())?;
    let wav_path = rec_dir.join(format!("{id}.wav"));
    std::fs::rename(&info.spool_path, &wav_path).map_err(|e| e.to_string())?;
    let captions = take_live_captions(live_captions);

    // 3. Create the mic recording without a transcript and queue work as requested.
    //    Use the supplied title or a localized Recording default.
    let cfg = load_settings(&app)?;
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());
    let switches = crate::meeting_language::to_millis(
        &switches,
        info.first_sample_at,
        cfg.effective_transcribe_language(),
    );
    let rec_title = resolve_recording_title(
        title,
        match lang {
            mojiroku_core::lang::Lang::Ja => "録音",
            mojiroku_core::lang::Lang::En => "Recording",
        },
    );
    let recording = mojiroku_core::Recording {
        id: id.clone(),
        source_type: mojiroku_core::SourceType::Mic,
        title: Some(rec_title),
        duration_ms,
        sample_rate,
        created_at: stopped_at,
    };
    insert_recording_and_maybe_enqueue_with_live_history(
        &app,
        &store,
        &queue,
        &recording,
        diarize,
        record_only,
        None,
        &translations,
        &captions,
        &switches,
        &participants.unwrap_or_default(),
        note.as_deref().unwrap_or_default(),
    )
}

/// The tags of a recording.
#[tauri::command]
pub(crate) fn get_tags(
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<Vec<String>, String> {
    store.tags(&recording_id).map_err(core_err)
}

/// Puts one tag on a recording or takes it off, and returns all of them.
#[tauri::command]
pub(crate) fn set_tag(
    store: State<'_, SqliteStore>,
    recording_id: String,
    tag: String,
    on: bool,
) -> Result<Vec<String>, String> {
    store.set_tag(&recording_id, &tag, on).map_err(core_err)
}

/// Every tag in use, the most used first.
#[tauri::command]
pub(crate) fn list_tags(store: State<'_, SqliteStore>) -> Result<Vec<String>, String> {
    store.list_tags().map_err(core_err)
}

/// The people who took part in a recording, in their order (Issue #489).
#[tauri::command]
pub(crate) fn get_participants(
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<Vec<String>, String> {
    store.participants(&recording_id).map_err(core_err)
}

/// Replace the whole list and return it cleaned.
#[tauri::command]
pub(crate) fn set_participants(
    store: State<'_, SqliteStore>,
    recording_id: String,
    names: Vec<String>,
) -> Result<Vec<String>, String> {
    store
        .set_participants(&recording_id, &names)
        .map_err(core_err)
}

/// What the user wrote to a recording, empty without a note (Issue #644).
#[tauri::command]
pub(crate) fn get_recording_note(
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<String, String> {
    store.note(&recording_id).map_err(core_err)
}

/// Replace the whole note. A text of only white space removes it.
#[tauri::command]
pub(crate) fn set_recording_note(
    store: State<'_, SqliteStore>,
    recording_id: String,
    content: String,
) -> Result<(), String> {
    // Quitting waits for the last words.
    let _saving = crate::saving::begin();
    store.set_note(&recording_id, &content).map_err(core_err)
}

/// Check screen and system audio access.
#[tauri::command]
pub(crate) fn check_system_audio_permission() -> bool {
    system_audio::check_permission()
}

/// Capture self on the mic and remote participants through system audio.
///
/// Use without_mic to capture Mac audio alone.
#[tauri::command]
pub(crate) fn start_meeting_recording(
    app: AppHandle,
    mic: State<'_, mic::MicState>,
    sys: State<'_, system_audio::SystemAudioState>,
    live: State<'_, live_stt::LiveSttState>,
    language: State<'_, MeetingLanguageState>,
    without_mic: Option<bool>,
) -> Result<(), String> {
    // Also without the microphone: a recording of it has the live captions.
    if mic::live_handle(&mic).is_some() {
        return Err("error.mic.busy".into());
    }
    let without_mic = without_mic.unwrap_or(false);
    let spool_dir = resolve_spool_dir(&app)?;
    let session = uuid::Uuid::new_v4();
    system_audio::start(&sys, spool_dir.join(format!("{session}-system.wav")))?;
    MEETING_WITHOUT_MIC.store(without_mic, Ordering::SeqCst);
    if without_mic {
        // Leave the microphone closed.
    } else if let Err(e) = mic::start(&mic, spool_dir.join(format!("{session}-mic.wav"))) {
        // Roll back by stopping system capture and discarding temporary audio.
        if let Ok(info) = system_audio::stop(&sys) {
            let _ = std::fs::remove_file(&info.spool_path);
        }
        // The error may already be a key such as error.mic.busy.
        return Err(format!("error.recording.mic_start: {e}"));
    }
    // Start live transcription last. Preview failures must leave capture running.
    let (mic, system) = (mic::live_handle(&mic), system_audio::live_handle(&sys));
    start_live_captions(&app, &live, &language, mic, system);
    Ok(())
}

/// Change the language of the running meeting from now on, for the live captions and the
/// final transcript (Issue #365). Settings stay as they are.
#[tauri::command]
pub(crate) fn set_meeting_language(
    state: State<'_, MeetingLanguageState>,
    language: String,
) -> Result<(), String> {
    crate::meeting_language::set(&state, &language)
}

/// The language of the running meeting, or `None` when no meeting runs.
#[tauri::command]
pub(crate) fn meeting_language(state: State<'_, MeetingLanguageState>) -> Option<String> {
    crate::meeting_language::current(&state.0)
}

/// Whether the current meeting started without a mic (Issue #347).
static MEETING_WITHOUT_MIC: AtomicBool = AtomicBool::new(false);

/// Stop and discard a meeting without transcription or persistence.
#[tauri::command]
pub(crate) async fn cancel_meeting_recording(
    mic: State<'_, mic::MicState>,
    sys: State<'_, system_audio::SystemAudioState>,
    live: State<'_, live_stt::LiveSttState>,
    language: State<'_, MeetingLanguageState>,
) -> Result<(), String> {
    // As in cancel_mic_recording.
    drop(live_stt::detach(&live));
    crate::meeting_language::take(&language);
    let without_mic = MEETING_WITHOUT_MIC.swap(false, Ordering::SeqCst);
    // Avoid touching a microphone that may belong to another recording.
    let mic = (!without_mic).then(|| mic::stop(&mic));
    let system = system_audio::stop(&sys);
    let mic = mic.and_then(Result::ok).map(|info| info.spool_path);
    let system = system.ok().map(|info| info.spool_path);
    for spool in [mic, system].into_iter().flatten() {
        let _ = std::fs::remove_file(spool);
    }
    Ok(())
}

/// Stop capture, save both tracks and mix for playback.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn stop_meeting_recording(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    mic: State<'_, mic::MicState>,
    sys: State<'_, system_audio::SystemAudioState>,
    live: State<'_, live_stt::LiveSttState>,
    queue: State<'_, JobQueue>,
    language: State<'_, MeetingLanguageState>,
    // Optional calendar event title.
    title: Option<String>,
    translations: Option<Vec<SavedLiveTranslation>>,
    // Save audio without transcription when true (Issue #224).
    record_only: Option<bool>,
    // Who took part (Issue #489). A list the store refuses is dropped, not an error.
    participants: Option<Vec<String>>,
    // What the user wrote during the recording (Issue #644).
    note: Option<String>,
) -> Result<StartJobResult, String> {
    let translations = translations.unwrap_or_default();
    validate_live_translations(&translations)
        .map_err(|e| format!("translation.history_invalid: {e}"))?;

    // 0. Stop both tracks and finalize WAVs. Keep any surviving track
    //    to avoid losing the meeting. Handle missing audio below.
    //    Stopped before the live worker is joined: the join waits for a live Whisper call that
    //    is already running, and the tracks kept recording during that wait (Issue #175 found
    //    minutes of extra audio after Stop on a slow CI runner).
    let _saving = crate::saving::begin();
    let without_mic = MEETING_WITHOUT_MIC.swap(false, Ordering::SeqCst);
    let sys_info = system_audio::stop(&sys).ok();
    let mic_info = if without_mic {
        None
    } else {
        mic::stop(&mic).ok()
    };
    // The time of Stop, taken before mixing and saving (Issue #469).
    let stopped_at = chrono::Utc::now().to_rfc3339();
    // 1. Tell the live worker to stop. It is joined once the tracks are at their permanent paths.
    let live_captions = live_stt::detach(&live);
    let switches = crate::meeting_language::take(&language);
    for e in [
        sys_info.as_ref().and_then(|i| i.spool_error.as_ref()),
        mic_info.as_ref().and_then(|i| i.spool_error.as_ref()),
    ]
    .into_iter()
    .flatten()
    {
        eprintln!("会議録音の書き出しで一部エラー（部分保存で続行）: {e}");
    }

    // Check system audio by peak RMS and mic audio separately.
    let sys_has = sys_info
        .as_ref()
        .map(|i| i.samples_written > 0 && i.peak_rms >= system_audio::SILENCE_RMS_THRESHOLD)
        .unwrap_or(false);
    let mic_has = mic_info
        .as_ref()
        .map(|i| i.samples_written > 0)
        .unwrap_or(false);
    if !sys_has && !mic_has {
        // Discard temporary audio.
        if let Some(i) = &sys_info {
            let _ = std::fs::remove_file(&i.spool_path);
        }
        if let Some(i) = &mic_info {
            let _ = std::fs::remove_file(&i.spool_path);
        }
        return Err("error.recording.meeting_silent".into());
    }

    // 2. Rename retained tracks to their permanent paths.
    //    Share the recording ID for prefix-based deletion.
    let id = uuid::Uuid::new_v4().to_string();
    let rec_dir = resolve_recordings_dir(&app)?;
    std::fs::create_dir_all(&rec_dir).map_err(|e| e.to_string())?;
    let mic_wav = rec_dir.join(format!("{id}-mic.wav"));
    let sys_wav = rec_dir.join(format!("{id}-system.wav"));
    if let Some(i) = &mic_info {
        if mic_has {
            std::fs::rename(&i.spool_path, &mic_wav).map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&i.spool_path);
        }
    }
    if let Some(i) = &sys_info {
        if sys_has {
            std::fs::rename(&i.spool_path, &sys_wav).map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&i.spool_path);
        }
    }
    // Join the live worker to release shared buffers and avoid
    // Metal and memory contention when final transcription loads Whisper.
    // The worker holds buffers through Arc and can finish its last tick after capture stops.
    // Its live transcript is saved with the recording below (ADR-0048).
    let mut captions = take_live_captions(live_captions);

    // Use the longer track for the meeting duration.
    let mic_rate = mic_info.as_ref().map(|i| i.sample_rate).unwrap_or(16_000);
    let sys_rate = sys_info.as_ref().map(|i| i.sample_rate).unwrap_or(48_000);
    let mic_dur = mic_info
        .as_ref()
        .map(|i| mic::duration_ms(i.samples_written as usize, i.channels, i.sample_rate))
        .unwrap_or(0);
    let sys_dur = sys_info
        .as_ref()
        .filter(|i| i.sample_rate > 0)
        .map(|i| i.samples_written * 1000 / i.sample_rate as u64)
        .unwrap_or(0);
    let duration_ms = mic_dur.max(sys_dur);
    let sample_rate = if sys_has { sys_rate } else { mic_rate };

    // Start offset between the tracks (Issue #65). System capture starts first and blocks
    // until it is ready, then the mic starts, so the mic's first sample lands δ later.
    // Measured from the first audio callback of each track, so it carries about one buffer
    // of delivery latency per side (tens of ms); good enough for turn order, not for
    // sample alignment. Only meaningful when both tracks were kept.
    let mic_offset_ms = match (
        mic_has && sys_has,
        mic_info.as_ref().and_then(|i| i.first_sample_at),
        sys_info.as_ref().and_then(|i| i.first_sample_at),
    ) {
        (true, Some(m), Some(s)) if m >= s => Some((m - s).as_millis() as i64),
        (true, Some(m), Some(s)) => Some(-((s - m).as_millis() as i64)),
        _ => None,
    };
    if let Some(d) = mic_offset_ms {
        eprintln!("meeting tracks: mic started {d} ms after system (stored as mic_offset_ms)");
    }
    mojiroku_core::store::place_in_recording(&mut captions, mic_offset_ms);
    // Language switches count from the first sample of the system audio, or of the mic when
    // no system audio was kept (Issue #365), as the transcription job reads them.
    let origin = match sys_has {
        true => sys_info.as_ref().and_then(|i| i.first_sample_at),
        false => mic_info.as_ref().and_then(|i| i.first_sample_at),
    };

    // 2.5. Generate the 48 kHz mono playback WAV on a separate thread.
    //    Read in chunks, downmix, resample and sum.
    //    Update (Issue #65): the start offset δ is applied as leading silence on the later
    //    track so seeking by transcript time lands on the right audio. Drift is still uncorrected.
    //    Mixing failure leaves individual tracks available for transcription.
    {
        let combined = rec_dir.join(format!("{id}.wav"));
        let mic_p = mic_has.then(|| mic_wav.clone());
        let sys_p = sys_has.then(|| sys_wav.clone());
        let mix_offset = mic_offset_ms.unwrap_or(0);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            const PLAYBACK_RATE: u32 = 48_000;
            if let Err(e) = crate::audio::mix::write_mixed_wav(
                mic_p.as_deref(),
                sys_p.as_deref(),
                &combined,
                PLAYBACK_RATE,
                mix_offset,
            ) {
                eprintln!("結合 WAV 書き出し失敗（再生用・処理は続行）: {e}");
            }
        })
        .await;
    }

    // 3. Create a meeting without a transcript, enqueue work and return.
    //    The worker detects one or both tracks from the saved files.
    let cfg = load_settings(&app)?;
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());
    // Read after the mix, just before the job takes its language from the same settings.
    let switches =
        crate::meeting_language::to_millis(&switches, origin, cfg.effective_transcribe_language());
    let rec_title = resolve_recording_title(
        title,
        match (lang, without_mic) {
            (mojiroku_core::lang::Lang::Ja, false) => "会議",
            (mojiroku_core::lang::Lang::En, false) => "Meeting",
            (mojiroku_core::lang::Lang::Ja, true) if cfg!(windows) => "PC の音声",
            (mojiroku_core::lang::Lang::En, true) if cfg!(windows) => "PC audio",
            (mojiroku_core::lang::Lang::Ja, true) => "Mac の音声",
            (mojiroku_core::lang::Lang::En, true) => "Mac audio",
        },
    );
    let recording = mojiroku_core::Recording {
        id: id.clone(),
        source_type: if without_mic {
            mojiroku_core::SourceType::System
        } else {
            mojiroku_core::SourceType::Live
        },
        title: Some(rec_title),
        duration_ms,
        sample_rate,
        created_at: stopped_at,
    };
    insert_recording_and_maybe_enqueue_with_live_history(
        &app,
        &store,
        &queue,
        &recording,
        false,
        record_only.unwrap_or(false),
        mic_offset_ms,
        &translations,
        &captions,
        &switches,
        &participants.unwrap_or_default(),
        note.as_deref().unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::{audio_exports, export_sources, with_sources, write_export, write_sources};

    #[test]
    fn audio_exports_follow_the_files_on_disk() {
        let dir = std::env::temp_dir().join(format!("mojiroku-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let touch = |name: &str| std::fs::write(dir.join(name), b"").unwrap();
        let kinds = |id: &str| audio_exports(&dir, id).unwrap().kinds;
        assert!(kinds("gone").is_empty());
        let gone = audio_exports(&dir, "gone").unwrap();
        assert!(!gone.not_wav && gone.can_cut);

        touch("m.wav");
        assert_eq!(kinds("m"), ["recording"]);
        touch("u.WAV");
        assert_eq!(kinds("u"), ["recording"]);
        // An imported mp3 is kept but not offered, and the UI says why.
        touch("i.mp3");
        assert!(kinds("i").is_empty());
        let mp3 = audio_exports(&dir, "i").unwrap();
        assert!(mp3.not_wav && !mp3.can_cut);
        // An imported FLAC file is not exported as WAV either, but a passage can be taken out of it.
        let pcm = dir.join("p.WAV");
        crate::commands::write_wav(&pcm, &[0.5; 900], 48_000, 1).unwrap();
        assert!(audio_exports(&dir, "p").unwrap().can_cut);
        let copy = mojiroku_core::audio::flac::copy_of(&pcm).unwrap();
        copy.take_the_place().unwrap();
        let flac = audio_exports(&dir, "p").unwrap();
        assert!(flac.not_wav && flac.can_cut);
        // Samples of another size.
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        };
        let wav = hound::WavWriter::create(dir.join("q.wav"), spec).unwrap();
        wav.finalize().unwrap();
        let fine = audio_exports(&dir, "q").unwrap();
        assert!(!fine.not_wav && !fine.can_cut);

        // A meeting: the combined playback <id>.wav is not offered; the mix is rebuilt.
        touch("g.wav");
        touch("g-mic.wav");
        touch("g-system.wav");
        assert_eq!(kinds("g"), ["mixed", "mic", "system"]);
        // Only one track kept: there is nothing to mix.
        touch("s-system.wav");
        assert_eq!(kinds("s"), ["system"]);
        assert!(export_sources(&dir, "s", "mixed").unwrap().is_empty());
        // One track is smaller already, the other not yet.
        touch("f.wav");
        touch("f-mic.flac");
        touch("f-system.wav");
        assert_eq!(kinds("f"), ["mixed", "mic", "system"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_export_goes_on_with_the_file_that_took_the_place_of_a_track() {
        let dir = std::env::temp_dir().join(format!("mojiroku-export-r-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("r-mic.wav");
        crate::commands::write_wav(&wav, &[0.5; 9_000], 48_000, 1).unwrap();
        let before = std::fs::read(&wav).unwrap();
        let out = dir.join("out");
        with_sources(
            || export_sources(&dir, "r", "mic"),
            |sources| {
                if wav.exists() {
                    let copy = mojiroku_core::audio::flac::copy_of(&wav).unwrap();
                    copy.take_the_place().unwrap();
                }
                write_sources(sources, &out, 0)
            },
        )
        .unwrap();
        assert!(std::fs::read(&out).unwrap() == before);
        // A failure for another reason is reported.
        let failed = with_sources(
            || export_sources(&dir, "r", "mic"),
            |_| Err("disk full".to_string()),
        );
        assert_eq!(failed, Err("disk full".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_export_does_not_keep_a_passage_that_was_removed_meanwhile() {
        use mojiroku_core::audio::silence::{prepare, Passage};
        let dir = std::env::temp_dir().join(format!("mojiroku-export-p-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out");
        for flac in [false, true] {
            let id = if flac { "f" } else { "w" };
            let mut file = dir.join(format!("{id}-mic.wav"));
            crate::commands::write_wav(&file, &[0.5; 9_000], 48_000, 1).unwrap();
            if flac {
                let copy = mojiroku_core::audio::flac::copy_of(&file).unwrap();
                file = copy.take_the_place().unwrap();
            }
            let removed = std::cell::Cell::new(false);
            with_sources(
                || export_sources(&dir, id, "mic"),
                |sources| {
                    write_sources(sources, &out, 0)?;
                    if !removed.replace(true) {
                        let passage = Passage {
                            file: file.clone(),
                            ms: 0..1_000,
                        };
                        prepare(&[passage])
                            .unwrap()
                            .apply(&Default::default())
                            .unwrap();
                    }
                    Ok(())
                },
            )
            .unwrap();
            let mut samples = hound::WavReader::open(&out).unwrap();
            assert!(samples.samples::<i16>().all(|s| s.unwrap() == 0), "{id}");
        }
        // Also when the audio was deleted after that.
        let file = dir.join("d-mic.wav");
        crate::commands::write_wav(&file, &[0.5; 9_000], 48_000, 1).unwrap();
        let kept = with_sources(
            || export_sources(&dir, "d", "mic"),
            |sources| {
                write_sources(sources, &out, 0)?;
                let passage = Passage {
                    file: file.clone(),
                    ms: 0..1_000,
                };
                prepare(&[passage])
                    .unwrap()
                    .apply(&Default::default())
                    .unwrap();
                std::fs::remove_file(&file).map_err(|e| e.to_string())
            },
        );
        assert_eq!(kept, Err("error.recording.audio_missing".to_string()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_position_counts_from_the_track_that_began_first() {
        let start = std::time::Instant::now();
        let later = start + std::time::Duration::from_millis(300);
        let position = |mic, sys| super::position_ms(mic, sys);
        assert_eq!(position(None, None), None);
        assert_eq!(position(Some((None, 0)), None), Some(0));
        assert_eq!(position(Some((Some(start), 5_000)), None), Some(5_000));
        assert_eq!(
            position(Some((Some(later), 5_000)), Some((Some(start), 5_100))),
            Some(5_300)
        );
        // No sound of the computer yet.
        assert_eq!(
            position(Some((Some(later), 5_000)), Some((None, 0))),
            Some(5_000)
        );
    }

    #[test]
    fn write_export_keeps_the_old_file_on_failure_and_refuses_the_recordings_folder() {
        let dir = std::env::temp_dir().join(format!("mojiroku-export-w-{}", std::process::id()));
        let rec = dir.join("recordings");
        std::fs::create_dir_all(&rec).unwrap();
        let dest = dir.join("out.wav");
        std::fs::write(&dest, b"old").unwrap();

        let failed = write_export(&rec, &dest, |tmp| {
            std::fs::write(tmp, b"partial").unwrap();
            Err("disk full".into())
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"old");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            2,
            "temp file removed"
        );

        write_export(&rec, &dest, |tmp| {
            std::fs::write(tmp, b"new").map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"new");

        // Any file in the recordings folder is refused, not only the exported track.
        let other_track = rec.join("r-system.wav");
        std::fs::write(&other_track, b"source").unwrap();
        assert_eq!(
            write_export(&rec, &other_track, |_| Ok(())),
            Err("error.recording.export_into_app_data".to_string())
        );
        assert_eq!(std::fs::read(&other_track).unwrap(), b"source");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
