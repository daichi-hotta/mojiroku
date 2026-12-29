//! mojiroku-core ML pipeline.
//!
//! Keep UI and Tauri out of core. Connect schemas and engines through high-level file transcription
//! and diarization functions. See docs/engineering/spec.md and docs/decisions/.

pub mod error;
pub mod schemas;

pub mod app_data;
pub mod audio;
pub mod backup;
pub mod calendar;
pub mod cancel;
pub mod claude_desktop;
pub mod combine;
pub mod crosstalk;
pub mod diarization;
pub mod dictation;
pub mod export;
pub mod ffi_guard;
pub mod first_use;
pub mod hardware;
mod helper;
pub mod lang;
pub mod live;
pub mod merge;
pub mod models;
#[cfg(windows)]
pub mod msix;
pub mod room;
pub mod store;
pub mod stt;
pub mod summarize;
pub mod vad;

use std::path::{Path, PathBuf};

pub use error::{CoreError, Result};
pub use schemas::*;

/// Offline transcription choices, captured before a job starts.
#[derive(Clone, Copy)]
pub struct TranscriptionOptions<'a> {
    pub language: Option<&'a str>,
    pub model: &'static models::WhisperModel,
    pub decoding: stt::DecodingStrategy,
    /// Names and jargon Whisper sees before every audio window (ADR-0059).
    pub terms: &'a [String],
    /// Language switches in system-track time, or in mic-track time when there is no system track.
    /// When present they replace `language` (#355).
    pub language_switches: &'a [LanguageSwitch],
    /// How to tell speakers apart when that is asked for (ADR-0067).
    pub diarization: models::DiarizationEngine,
    /// The `mojiroku-stt` program, for the models that need it (ADR-0066, ADR-0067).
    pub helper: Option<&'a Path>,
    /// What the live captions of this recording said, in its time. Words that only they have are
    /// added to the transcript (ADR-0077). For a file of one track, only the captions of that track.
    pub live_captions: &'a [store::SavedLiveCaption],
}

impl Default for TranscriptionOptions<'_> {
    fn default() -> Self {
        Self {
            language: None,
            model: models::select_whisper_model(None),
            decoding: stt::FILE_DECODING,
            terms: &[],
            language_switches: &[],
            // The only way that works without a `helper`. The app sets both.
            diarization: models::DiarizationEngine::Pyannote,
            helper: None,
            live_captions: &[],
        }
    }
}

/// The switches in mic-track time: `mic_offset_ms` earlier, never below 0.
fn mic_language_switches(switches: &[LanguageSwitch], mic_offset_ms: i64) -> Vec<LanguageSwitch> {
    let mut mic = switches.to_vec();
    for switch in &mut mic {
        switch.at_ms = switch
            .at_ms
            .saturating_add_signed(mic_offset_ms.saturating_neg());
    }
    mic
}

/// Exercise the path from frontend invocation across crates.
pub fn health() -> String {
    format!("mojiroku-core v{} ok", env!("CARGO_PKG_VERSION"))
}

/// Report stage, completed bytes and optional total.
pub type StageProgressFn<'a> = dyn Fn(&str, u64, Option<u64>) + 'a;

/// Adapt progress to model downloads.
fn download_progress<'a>(
    on_progress: Option<&'a StageProgressFn<'a>>,
) -> impl Fn(u64, Option<u64>) + 'a {
    move |done, total| {
        if let Some(cb) = on_progress {
            cb("download", done, total);
        }
    }
}

/// Save speaker turns as JSON only when MOJIROKU_DEBUG_TURNS specifies a path (#65).
/// Continue processing if the diagnostic write fails.
fn debug_dump_turns(turns: &[diarization::SpeakerTurn]) {
    let Some(path) = std::env::var_os("MOJIROKU_DEBUG_TURNS") else {
        return;
    };
    let rows: Vec<_> = turns
        .iter()
        .map(|t| serde_json::json!({"start_ms": t.start_ms, "end_ms": t.end_ms, "speaker_id": t.speaker_id}))
        .collect();
    if let Err(e) = std::fs::write(&path, serde_json::to_vec_pretty(&rows).unwrap_or_default()) {
        eprintln!(
            "MOJIROKU_DEBUG_TURNS: could not write {}: {e}",
            std::path::Path::new(&path).display()
        );
    }
}

/// Check for cancellation at each stage boundary.
fn report_stage(on_progress: Option<&StageProgressFn<'_>>, stage: &str) -> Result<()> {
    cancel::check()?;
    if let Some(cb) = on_progress {
        cb(stage, 0, None);
    }
    Ok(())
}

/// Try to obtain VAD without requiring a successful download.
/// The lines can still have long pauses in them, which [`stt::cut_long_pauses`] takes out.
fn transcribe_pcm(
    model_path: &Path,
    models_dir: &Path,
    pcm: &[f32],
    options: TranscriptionOptions<'_>,
    on_pct: Option<&dyn Fn(i32)>,
) -> Result<(schemas::Transcript, stt::TalkTimes)> {
    // Silero VAD reduces hallucinations on silence.
    let vad_path = models::ensure_model(
        models::DEFAULT_VAD_MODEL,
        &models::vad_model_url(models::DEFAULT_VAD_MODEL),
        models_dir,
        None,
    )
    .ok();
    if options.model.engine == models::TranscriptionEngine::Cohere {
        let engine = stt::helper::HelperStt {
            exe: options.helper.ok_or_else(|| {
                CoreError::Model("error.transcribe.helper_failed: no program given".into())
            })?,
            model_path,
            vad_model_path: vad_path.as_deref(),
            language_switches: options.language_switches,
        };
        // It cuts its lines at the pauses itself.
        let transcript = engine.transcribe(pcm, options.language, on_pct)?;
        return Ok((transcript, Vec::new()));
    }
    let engine = stt::WhisperStt::load(model_path, vad_path)?
        .with_terms(options.terms)
        .for_whole_recordings()
        .with_language_switches(options.language_switches);
    engine.transcribe_with_talk_times(pcm, options.language, options.decoding, on_pct)
}

/// Get the models and tell the speakers of `pcm` apart. `pcm` is the original 16 kHz audio, before
/// VAD, so that the times stay aligned (ADR-0009). With `finish_anyway`, pyannote does the job when
/// Nemotron cannot be downloaded.
fn diarize_pcm(
    pcm: &[f32],
    models_dir: &Path,
    engine: models::DiarizationEngine,
    finish_anyway: bool,
    helper: Option<&Path>,
    lang: lang::Lang,
    on_progress: Option<&models::ProgressFn<'_>>,
) -> Result<diarization::DiarizationResult> {
    use diarization::Diarizer;
    let emb = models::ensure_model(
        models::DEFAULT_DIAR_EMB_MODEL,
        models::diar_emb_url(),
        models_dir,
        on_progress,
    )?;
    let nemotron = match engine {
        models::DiarizationEngine::Pyannote => None,
        models::DiarizationEngine::Nemotron => {
            let model = models::ensure_model(
                models::NEMOTRON_DIAR_MODEL,
                &models::nemotron_diar_url(),
                models_dir,
                on_progress,
            );
            // The download does not see a stop, and pyannote cannot stop midway.
            cancel::check()?;
            if finish_anyway {
                nemotron_unless_missing(model, || {
                    models::ensure_diar_seg_model(models_dir, on_progress)
                })?
            } else {
                Some(model?)
            }
        }
    };
    let diar = match nemotron {
        None => {
            let seg = models::ensure_diar_seg_model(models_dir, on_progress)?;
            diarization::SherpaDiarizer::new(seg, emb, diarization::DEFAULT_THRESHOLD, lang)
                .diarize(pcm, 16_000)?
        }
        Some(model_path) => diarization::nemotron::NemotronDiarizer {
            exe: helper.ok_or_else(|| {
                CoreError::Model("error.diarize.helper_failed: no program given".into())
            })?,
            model_path: &model_path,
            emb_model: &emb,
            lang,
        }
        .diarize(pcm, 16_000)?,
    };
    // Check cancellation as soon as sherpa-onnx finishes because it cannot stop midway.
    cancel::check()?;
    debug_dump_turns(&diar.turns);
    Ok(diar)
}

/// The Nemotron model, or `None` when only the segmentation model is there or can be downloaded:
/// after an update a Mac without a network must still finish its transcripts (ADR-0070).
fn nemotron_unless_missing(
    nemotron: Result<PathBuf>,
    segmentation: impl FnOnce() -> Result<PathBuf>,
) -> Result<Option<PathBuf>> {
    match nemotron {
        Ok(path) => Ok(Some(path)),
        Err(error) => {
            if segmentation().is_err() {
                return Err(error);
            }
            eprintln!("diarization: Nemotron is missing ({error}), using pyannote");
            Ok(None)
        }
    }
}

/// Prepare models and transcribe an audio file.
pub fn transcribe_file(
    audio_path: &Path,
    models_dir: &Path,
    language: Option<&str>,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<schemas::Transcript> {
    transcribe_file_with_decoding(
        audio_path,
        models_dir,
        language,
        stt::FILE_DECODING,
        on_progress,
    )
}

/// The product file pipeline with an explicit decoder for reproducible A/B evaluation.
pub fn transcribe_file_with_decoding(
    audio_path: &Path,
    models_dir: &Path,
    language: Option<&str>,
    decoding: stt::DecodingStrategy,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<schemas::Transcript> {
    transcribe_file_with_options(
        audio_path,
        models_dir,
        TranscriptionOptions {
            language,
            decoding,
            ..Default::default()
        },
        on_progress,
    )
}

/// The product file pipeline with explicit offline model and decoding choices.
pub fn transcribe_file_with_options(
    audio_path: &Path,
    models_dir: &Path,
    options: TranscriptionOptions<'_>,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<schemas::Transcript> {
    let (mut transcript, talk_ms) =
        transcribe_file_with_pauses(audio_path, models_dir, options, on_progress, true)?;
    combine::add_missing_words(&mut transcript, options.live_captions);
    stt::cut_long_pauses(&mut transcript, &talk_ms);
    Ok(transcript)
}

/// The lines before the steps that need their whole time, and what [`stt::cut_long_pauses`] needs after them.
///
/// Control Whisper percentage reporting with emit_pct. Repeated inference in meetings resets
/// percentage and ETA, so reserve percentages for single-file transcription and show elapsed time
/// otherwise (ADR-0024).
pub fn transcribe_file_with_pauses(
    audio_path: &Path,
    models_dir: &Path,
    options: TranscriptionOptions<'_>,
    on_progress: Option<&StageProgressFn<'_>>,
    emit_pct: bool,
) -> Result<(schemas::Transcript, stt::TalkTimes)> {
    // 1. Ensure models are available.
    let dl_cb = download_progress(on_progress);
    let model_path = models::ensure_model(
        options.model.file,
        &models::whisper_model_url(options.model.file),
        models_dir,
        Some(&dl_cb),
    )?;

    // 2. Decode to mono 16 kHz f32.
    report_stage(on_progress, "decode")?;
    let pcm = audio::decode_to_pcm16k_mono(audio_path)?;

    // 3. Forward Whisper's percentage during transcription.
    //    The frontend uses the presence of a total to decide whether to show an ETA.
    report_stage(on_progress, "transcribe")?;
    let pct_adapter;
    let on_pct: Option<&dyn Fn(i32)> = match (emit_pct, on_progress) {
        (true, Some(cb)) => {
            pct_adapter = move |pct: i32| cb("transcribe", pct.max(0) as u64, Some(100));
            Some(&pct_adapter)
        }
        _ => None,
    };
    transcribe_pcm(&model_path, models_dir, &pcm, options, on_pct)
}

/// Transcribe and diarize an audio file.
///
/// Use VAD for transcription and original audio for diarization (ADR-0009).
///
/// Use language as a Whisper hint.
pub fn transcribe_and_diarize_file(
    audio_path: &Path,
    models_dir: &Path,
    language: Option<&str>,
    lang: lang::Lang,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<(
    schemas::Transcript,
    Vec<schemas::Speaker>,
    Vec<diarization::SpeakerEmbedding>,
)> {
    transcribe_and_diarize_file_with_options(
        audio_path,
        models_dir,
        TranscriptionOptions {
            language,
            ..Default::default()
        },
        lang,
        on_progress,
    )
}

/// Offline model selection also applies when speaker separation is requested.
pub fn transcribe_and_diarize_file_with_options(
    audio_path: &Path,
    models_dir: &Path,
    options: TranscriptionOptions<'_>,
    lang: lang::Lang,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<(
    schemas::Transcript,
    Vec<schemas::Speaker>,
    Vec<diarization::SpeakerEmbedding>,
)> {
    let dl_cb = download_progress(on_progress);

    // 1. Prepare Whisper and decode the source to 16 kHz.
    let model_path = models::ensure_model(
        options.model.file,
        &models::whisper_model_url(options.model.file),
        models_dir,
        Some(&dl_cb),
    )?;
    report_stage(on_progress, "decode")?;
    let pcm = audio::decode_to_pcm16k_mono(audio_path)?;

    // 2. Transcribe with VAD. Suppress percentage because diarization and merging follow.
    //    Completing transcription alone would look like overall completion.
    report_stage(on_progress, "transcribe")?;
    let (mut transcript, talk_ms) = transcribe_pcm(&model_path, models_dir, &pcm, options, None)?;
    // Before the speakers, so that they are found for new lines too.
    combine::add_missing_words(&mut transcript, options.live_captions);

    // 3. Diarize the original PCM before VAD.
    report_stage(on_progress, "diarization")?;
    let (engine, helper) = (options.diarization, options.helper);
    let diar = diarize_pcm(&pcm, models_dir, engine, true, helper, lang, Some(&dl_cb))?;

    // 4. Map speaker turns onto segments.
    report_stage(on_progress, "merge")?;
    merge::assign_speakers(&mut transcript, &diar);
    stt::cut_long_pauses(&mut transcript, &talk_ms);
    Ok((transcript, diar.speakers, diar.embeddings))
}

/// Transcribe a dual-track meeting.
///
/// Separate tracks preserve source attribution despite clock drift.
///
/// `mic_offset_ms`: how much later the mic track started than the system track (Issue #65),
/// as stored on the recording; 0 when unknown. Applied in [`merge::merge_tracks`].
pub fn transcribe_meeting_dual_track(
    mic_path: &Path,
    system_path: &Path,
    models_dir: &Path,
    language: Option<&str>,
    lang: lang::Lang,
    mic_offset_ms: i64,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<(
    schemas::Transcript,
    Vec<schemas::Speaker>,
    Vec<diarization::SpeakerEmbedding>,
)> {
    transcribe_meeting_dual_track_with_options(
        mic_path,
        system_path,
        models_dir,
        TranscriptionOptions {
            language,
            ..Default::default()
        },
        lang,
        mic_offset_ms,
        on_progress,
    )
}

/// Use the same captured model for both tracks of a recorded meeting.
pub fn transcribe_meeting_dual_track_with_options(
    mic_path: &Path,
    system_path: &Path,
    models_dir: &Path,
    options: TranscriptionOptions<'_>,
    lang: lang::Lang,
    mic_offset_ms: i64,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<(
    schemas::Transcript,
    Vec<schemas::Speaker>,
    Vec<diarization::SpeakerEmbedding>,
)> {
    let [mic_captions, system_captions] =
        store::captions_by_track(options.live_captions, mic_offset_ms);
    // Transcribe and diarize remote system audio, collecting voiceprints.
    let system_options = TranscriptionOptions {
        live_captions: &system_captions,
        ..options
    };
    let (system, system_speakers, system_embeddings) = transcribe_and_diarize_file_with_options(
        system_path,
        models_dir,
        system_options,
        lang,
        on_progress,
    )?;
    // Transcribe the mic only. Suppress percentage here too.
    //    Use elapsed time to avoid suggesting this is overall progress.
    let mic_switches = mic_language_switches(options.language_switches, mic_offset_ms);
    let mic_options = TranscriptionOptions {
        language_switches: &mic_switches,
        ..options
    };
    let (mut mic, talk_ms) =
        transcribe_file_with_pauses(mic_path, models_dir, mic_options, on_progress, false)?;
    cancel::check()?;
    // Remote voices leaking into the mic (speakers instead of headphones) come back as faint
    // duplicate or invented mic text; drop those segments before merging (ADR-0050).
    if system.segments.is_empty() {
        combine::add_missing_words(&mut mic, &mic_captions);
    } else {
        crosstalk::filter_mic_track(
            &mut mic,
            &mic_captions,
            mic_path,
            system_path,
            mic_offset_ms,
        )?;
        cancel::check()?;
    }
    // Merge mic as self and system audio as diarized speakers.
    let tracks = room::Tracks {
        mic: mic_path,
        system: system_path,
        mic_offset_ms,
    };
    let room = people_in_the_room(
        tracks,
        models_dir,
        options.diarization,
        options.helper,
        system_speakers.len(),
        lang,
        on_progress,
    )?
    .unwrap_or_default();
    room.assign(&mut mic);
    stt::cut_long_pauses(&mut mic, &talk_ms);
    let (transcript, mut speakers) =
        merge::merge_tracks(mic, system, system_speakers, lang, mic_offset_ms);
    speakers.extend_from_slice(room.speakers());
    let mut embeddings = system_embeddings;
    embeddings.extend_from_slice(room.embeddings());
    Ok((transcript, speakers, embeddings))
}

/// The people at the microphone when the user is not alone (ADR-0085). Only Nemotron tells one person from
/// several well enough. Best effort: `None` when nobody could look, which says nothing about the people.
pub fn people_in_the_room(
    tracks: room::Tracks<'_>,
    models_dir: &Path,
    engine: models::DiarizationEngine,
    helper: Option<&Path>,
    people_online: usize,
    lang: lang::Lang,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<Option<room::Room>> {
    if engine != models::DiarizationEngine::Nemotron {
        return Ok(None);
    }
    report_stage(on_progress, "diarization")?;
    let dl_cb = download_progress(on_progress);
    let diarize =
        |pcm: &[f32]| diarize_pcm(pcm, models_dir, engine, false, helper, lang, Some(&dl_cb));
    match room::Room::at_the_microphone(tracks, people_online, lang, diarize) {
        Err(CoreError::Cancelled) => Err(CoreError::Cancelled),
        Err(error) => {
            eprintln!("diarization: cannot look for people at the microphone: {error}");
            Ok(None)
        }
        Ok(room) => {
            let others = room.speakers().len();
            eprintln!("diarization: {others} people at the microphone besides the user");
            Ok(Some(room))
        }
    }
}

/// Find speaker turns in an audio file.
///
/// Always diarize original audio to preserve timing (ADR-0009).
///
/// `helper` is the `mojiroku-stt` program, which only Nemotron needs (ADR-0067).
pub fn diarize_file(
    audio_path: &Path,
    models_dir: &Path,
    engine: models::DiarizationEngine,
    helper: Option<&Path>,
    lang: lang::Lang,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<diarization::DiarizationResult> {
    let dl_cb = download_progress(on_progress);
    // Decode original audio to mono 16 kHz without VAD.
    report_stage(on_progress, "decode")?;
    let pcm = audio::decode_to_pcm16k_mono(audio_path)?;
    report_stage(on_progress, "diarization")?;
    // No stand-in here: the recording keeps the speakers it has when this fails.
    diarize_pcm(&pcm, models_dir, engine, false, helper, lang, Some(&dl_cb))
}

/// Tell the speakers of a file apart with pyannote and a known number of people. The app does not
/// use this: it is for measuring whether the number helps (#482).
pub fn diarize_file_with_num_speakers(
    audio_path: &Path,
    models_dir: &Path,
    num_speakers: u16,
    lang: lang::Lang,
    on_progress: Option<&StageProgressFn<'_>>,
) -> Result<diarization::DiarizationResult> {
    use diarization::Diarizer;
    let dl_cb = download_progress(on_progress);
    report_stage(on_progress, "decode")?;
    let pcm = audio::decode_to_pcm16k_mono(audio_path)?;
    let seg = models::ensure_diar_seg_model(models_dir, Some(&dl_cb))?;
    let emb = models::ensure_model(
        models::DEFAULT_DIAR_EMB_MODEL,
        models::diar_emb_url(),
        models_dir,
        Some(&dl_cb),
    )?;
    report_stage(on_progress, "diarization")?;
    let result = diarization::SherpaDiarizer::new(seg, emb, diarization::DEFAULT_THRESHOLD, lang)
        .with_num_speakers(Some(num_speakers))
        .diarize(&pcm, 16_000)?;
    debug_dump_turns(&result.turns);
    Ok(result)
}

// Tauri coordinates local llama.cpp summaries through a separate sidecar.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_reports_ok() {
        assert!(health().contains("ok"));
    }

    #[test]
    fn mic_switches_move_earlier_by_the_offset_but_not_below_zero() {
        let sw = |at_ms| LanguageSwitch {
            at_ms,
            language: "en".into(),
        };
        let at = |list: Vec<LanguageSwitch>| list.iter().map(|s| s.at_ms).collect::<Vec<_>>();
        let list = [sw(0), sw(300), sw(61_200)];
        assert_eq!(at(mic_language_switches(&list, 640)), [0, 0, 60_560]);
        assert_eq!(at(mic_language_switches(&list, -25)), [25, 325, 61_225]);
        assert_eq!(at(mic_language_switches(&list, 0)), [0, 300, 61_200]);
    }

    #[test]
    fn a_missing_nemotron_model_does_not_stop_a_mac_that_has_the_other_one() {
        let missing = || Err(CoreError::Model("error.model.download: offline".into()));
        let nemotron = nemotron_unless_missing(Ok("nemotron".into()), || panic!("not needed"));
        assert_eq!(nemotron.unwrap(), Some("nemotron".into()));
        let other = nemotron_unless_missing(missing(), || Ok("pyannote".into()));
        assert_eq!(other.unwrap(), None);
        // With neither, the user reads why the model of the chosen way did not come.
        let neither = nemotron_unless_missing(missing(), || Err(CoreError::Model("other".into())));
        assert!(neither.unwrap_err().to_string().contains("offline"));
    }
}
