//! Keep the two tracks of a meeting as FLAC in place of WAV, while the job worker has nothing to do
//! (ADR-0090). The samples stay the same.

use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use mojiroku_core::audio::flac;
use mojiroku_core::store::SqliteStore;
use mojiroku_core::CoreError;
use tauri::{AppHandle, Manager};

use crate::commands::audio_storage::{entries, Track};

/// Make one track smaller, or wait for `wake` when there is none. `wake` also stops the work: the
/// track then stays a WAV file for now. `kept` has the files that could not be replaced; they are
/// tried again after the next start of the app.
pub(crate) async fn until(
    wake: impl Future<Output = ()>,
    app: &AppHandle,
    kept: &mut HashSet<PathBuf>,
) {
    let next = match crate::calls::is_recording(app) {
        true => None,
        false => next_track(app, kept).unwrap_or_else(|e| {
            eprintln!("[tracks] cannot look for tracks: {e}");
            None
        }),
    };
    let Some((id, wav)) = next else {
        return wake.await;
    };
    let stop = Arc::new(AtomicBool::new(false));
    let mut work = {
        let (app, wav, stop) = (app.clone(), wav.clone(), Arc::clone(&stop));
        tauri::async_runtime::spawn_blocking(move || {
            let _cancel = mojiroku_core::cancel::scope(stop);
            replace(&app.state::<SqliteStore>(), &id, &wav)
        })
    };
    let done = tokio::select! {
        done = &mut work => done,
        () = wake => {
            stop.store(true, Ordering::Relaxed);
            work.await
        }
    };
    let failed = match done {
        Ok(Ok(())) => return,
        Ok(Err(e)) => e.to_string(),
        Err(join) => join.to_string(),
    };
    eprintln!("[tracks] a track stays a WAV file: {failed}");
    kept.insert(wav);
}

/// The WAV file of a track of a saved recording. A recording that is being saved is not in the
/// database yet, so its files are left alone.
fn next_track(
    app: &AppHandle,
    kept: &HashSet<PathBuf>,
) -> Result<Option<(String, PathBuf)>, String> {
    let rec_dir = crate::commands::resolve_recordings_dir(app)?;
    let files: HashSet<PathBuf> = entries(&rec_dir)?.into_iter().map(|e| e.path()).collect();
    let recordings = app
        .state::<SqliteStore>()
        .list_recordings()
        .map_err(|e| e.to_string())?;
    let ids = recordings.into_iter().map(|r| r.id);
    Ok(first_wav_track(&rec_dir, ids, |wav| {
        files.contains(wav) && !kept.contains(wav)
    }))
}

fn first_wav_track(
    rec_dir: &Path,
    ids: impl Iterator<Item = String>,
    wanted: impl Fn(&Path) -> bool,
) -> Option<(String, PathBuf)> {
    ids.flat_map(|id| Track::ALL.map(|track| (id.clone(), track.file_name(&id, "wav"))))
        .map(|(id, name)| (id, rec_dir.join(name)))
        .find(|(_, wav)| wanted(wav))
}

fn replace(store: &SqliteStore, id: &str, wav: &Path) -> Result<(), CoreError> {
    let copy = match flac::copy_of(wav) {
        Err(CoreError::Cancelled) => return Ok(()),
        copy => copy?,
    };
    // A job was queued or the recording deleted meanwhile: the copy goes away.
    match store.with_unused_audio(id, || copy.take_the_place()) {
        Ok(replaced) => replaced.map(|_| ()),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mojiroku_core::store::JobParams;
    use mojiroku_core::{Recording, SourceType};

    #[test]
    fn a_track_is_replaced_unless_a_job_needs_it() {
        let dir = std::env::temp_dir().join(format!("mojiroku-smaller-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = SqliteStore::open_in_memory().unwrap();
        store
            .insert_recording_only(&Recording {
                id: "r".into(),
                source_type: SourceType::Live,
                title: None,
                duration_ms: 0,
                sample_rate: 48_000,
                created_at: String::new(),
            })
            .unwrap();
        // The file for playback is not a track.
        std::fs::write(dir.join("r.wav"), b"").unwrap();
        for name in ["r-mic.wav", "r-system.wav", "saving-mic.wav"] {
            crate::commands::write_wav(&dir.join(name), &[0.5; 9_000], 48_000, 1).unwrap();
        }
        let next = || first_wav_track(&dir, ["r".to_string()].into_iter(), |wav| wav.is_file());

        let (id, mic) = next().unwrap();
        assert_eq!(mic, dir.join("r-mic.wav"));
        replace(&store, &id, &mic).unwrap();
        assert!(!mic.exists() && dir.join("r-mic.flac").is_file());

        let (id, system) = next().unwrap();
        assert_eq!(system, dir.join("r-system.wav"));
        let params: JobParams =
            serde_json::from_str(r#"{"diarize":true,"stt_lang":null,"lang":"ja"}"#).unwrap();
        store.enqueue_job("j", "r", "transcribe", &params).unwrap();
        replace(&store, &id, &system).unwrap();
        assert!(system.is_file());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
        store.set_job_running("j").unwrap();
        store.set_job_done("j").unwrap();
        replace(&store, &id, &system).unwrap();
        assert_eq!(next(), None);

        // Sound that cannot be read is an error and stays.
        std::fs::write(&system, b"RIFF").unwrap();
        assert!(replace(&store, &id, &system).is_err());
        assert!(system.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
