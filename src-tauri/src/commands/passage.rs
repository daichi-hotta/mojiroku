//! Remove a passage of a recording: silence in its audio, and no line of it left (ADR-0095).

use super::history::{belongs_to_recording, is_recording_id};
use super::*;
use mojiroku_core::audio::silence::{self, Passage};
use mojiroku_core::CoreError;
use std::cell::Cell;
use std::ops::Range;
use std::path::Path;
use tauri::State;

/// Remove what was said between two times of the transcript. `lines` is how many lines the user saw go. The
/// passage cannot be brought back. Without `end_ms` it goes to the end of the audio, which can be after the last
/// line and after the length that was saved.
#[tauri::command(async)]
pub(crate) fn remove_passage(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    cancels: State<'_, super::transcription::SummarizeCancels>,
    recording_id: String,
    start_ms: u64,
    end_ms: Option<u64>,
    lines: usize,
) -> Result<(), String> {
    if !is_recording_id(&recording_id) {
        return Err("error.recording.not_found".to_string());
    }
    // Minutes that are being made have read the lines already.
    let minutes_free = || match cancels.0.is_running(&recording_id) {
        true => Err(CoreError::Db("error.segment.busy".into())),
        false => Ok(()),
    };
    minutes_free().map_err(core_err)?;
    let rec_dir = resolve_recordings_dir(&app)?;
    let offset = store.get_mic_offset_ms(&recording_id).map_err(core_err)?;
    // Quitting waits, so that the lines go with the sound.
    let _quit_later = crate::saving::begin();
    let mut tries = 0;
    let (begun, silent) = (Cell::new(false), Cell::new(false));
    loop {
        tries += 1;
        let ms = start_ms..end_ms.unwrap_or(THE_END_MS);
        let passages = passages(&rec_dir, &recording_id, &ms, offset.unwrap_or(0))?;
        let removed = silence::prepare(&passages).and_then(|prepared| {
            store.remove_passage(&recording_id, ms, lines, || {
                // Again, because the preparation can take long.
                minutes_free()?;
                let _files = audio_storage::change_files();
                prepared.apply(&begun)?;
                silent.set(!passages.is_empty());
                Ok(())
            })
        });
        match removed {
            // A track became a FLAC file meanwhile, or another passage was removed.
            Err(CoreError::Cancelled) if tries < 3 => {}
            // Not every error means that nothing happened.
            Err(e) if silent.get() => return Err(format!("error.passage.lines: {e}")),
            Err(e) if begun.get() => return Err(format!("error.passage.half: {e}")),
            Err(e @ (CoreError::Cancelled | CoreError::Audio(_) | CoreError::Io(_))) => {
                return Err(cannot_silence(e));
            }
            Err(e) => return Err(core_err(e)),
            Ok(()) => {
                // A question that is being answered has read the lines, or minutes that can quote them.
                app.state::<super::ask::AskCancels>()
                    .0
                    .cancel_where(|key| super::ask::is_about(key, &recording_id));
                return Ok(());
            }
        }
    }
}

/// Later than any recording ends (49 days), and small enough to count samples with.
const THE_END_MS: u64 = u32::MAX as u64;

fn cannot_silence(e: CoreError) -> String {
    format!("error.passage.audio: {e}")
}

/// The files of the recording, each with the passage in its own time. The transcript and the file for playback
/// begin with the track that began first, so the other track is behind them by the offset.
fn passages(
    rec_dir: &Path,
    id: &str,
    ms: &Range<u64>,
    mic_offset_ms: i64,
) -> Result<Vec<Passage>, String> {
    let (mic, system) = mojiroku_core::merge::track_shifts_ms(mic_offset_ms);
    let mut passages = Vec::new();
    for entry in audio_storage::entries(rec_dir)? {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| belongs_to_recording(n, id)) else {
            continue;
        };
        // A copy that is not finished goes away by itself.
        if name.ends_with("-part") {
            continue;
        }
        // An imported file keeps its name's capitals.
        let format = name.rsplit('.').next().unwrap_or_default();
        if !["wav", "flac"]
            .iter()
            .any(|f| f.eq_ignore_ascii_case(format))
        {
            return Err("error.passage.format".to_string());
        }
        let shift = match &name[id.len()..] {
            rest if rest.starts_with("-mic.") => mic,
            rest if rest.starts_with("-system.") => system,
            _ => 0,
        };
        passages.push(Passage {
            file: entry.path(),
            ms: ms.start.saturating_sub(shift)..ms.end.saturating_sub(shift),
        });
    }
    Ok(passages)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-1111-4111-8111-111111111111";

    #[test]
    fn each_file_has_the_passage_in_its_own_time() {
        let dir = std::env::temp_dir().join(format!("mojiroku-passages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str| std::fs::write(dir.join(name), b"").unwrap();
        for end in [".wav", "-mic.flac", "-system.wav", "-system.flac-part"] {
            put(&format!("{ID}{end}"));
        }
        put("22222222-2222-4222-8222-222222222222.m4a");
        let found = |offset| {
            let mut found: Vec<_> = passages(&dir, ID, &(100..900), offset)
                .unwrap()
                .into_iter()
                .map(|p| {
                    let name = p.file.file_name().unwrap().to_str().unwrap();
                    (name[ID.len()..].to_string(), p.ms)
                })
                .collect();
            found.sort_by(|a, b| a.0.cmp(&b.0));
            found.into_iter().map(|(_, ms)| ms).collect::<Vec<_>>()
        };
        // -mic.flac, -system.wav, .wav
        assert_eq!(found(0), [100..900, 100..900, 100..900]);
        assert_eq!(found(250), [0..650, 100..900, 100..900]);
        assert_eq!(found(-50), [100..900, 50..850, 100..900]);
        put(&format!("{ID}.FLAC"));
        assert_eq!(found(0).len(), 4);
        put(&format!("{ID}.m4a"));
        let refused = passages(&dir, ID, &(0..1), 0).err();
        assert_eq!(refused.as_deref(), Some("error.passage.format"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
