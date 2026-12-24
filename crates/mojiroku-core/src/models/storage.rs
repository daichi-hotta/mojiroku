//! Manage models on this Mac and remove unused ones (Issue #225, Settings > AI Models > Storage).
//!
//! Only files from the shipped catalog are listed or deleted. A file name from the webview is
//! never joined to a path unless it matches a catalog entry, so `../x` cannot reach other files.
//!
//! **A model in use is never deleted** (Daichi, 2026-12-19). In use means:
//! - always: the live-caption model (turbo), voice activity detection, and the
//!   segmentation and voiceprint models. Meetings and every transcription job need them or fall
//!   back on them (ADR-0070), so deleting one only starts a re-download the next time.
//! - the transcription model chosen in Settings, and the model a pending or running job was
//!   queued with (`JobParams::transcription_model`). The same for `diarization_model`.
//! - the summary model the next summary would use, and the one title generation would use
//!   (they differ when the chosen model is not downloaded yet).
//! - the translation model while a meeting is recording (translation can start at any time).
//! - any file whose download is running right now (checked under the download lock).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{
    cached_summary_model, model_download_lock, select_diarization_engine,
    select_summary_model_with, select_whisper_model, DiarizationEngine, DEFAULT_DIAR_EMB_MODEL,
    DEFAULT_DIAR_SEG_MODEL, DEFAULT_VAD_MODEL, DEFAULT_WHISPER_MODEL, NEMOTRON_DIAR_MODEL,
    SUMMARY_MODELS, TRANSLATION_MODEL_FILE, WHISPER_MODELS,
};
use crate::error::{CoreError, Result};

/// What a model file is for. The UI picks its label from this and the file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelKind {
    Transcription,
    VoiceDetection,
    Diarization,
    Summary,
    Translation,
}

/// One catalog model that has bytes on disk (complete, or a partial download).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredModel {
    pub file: String,
    pub kind: ModelKind,
    /// Bytes on disk: the model file plus its partial download files.
    pub bytes: u64,
    /// The model file itself is there (not only a partial download).
    pub complete: bool,
    pub in_use: bool,
}

/// What the app needs right now. The caller (src-tauri) reads Settings, the job queue and
/// the meeting state; this module only decides.
#[derive(Debug, Default)]
pub struct ModelUse<'a> {
    /// `Settings::transcription_model` (empty or unknown means turbo).
    pub transcription_model: &'a str,
    /// `Settings::requested_local_summary_model()`.
    pub summary_model: Option<&'a str>,
    pub total_memory_bytes: Option<u64>,
    /// `transcription_model` of every pending or running job.
    pub job_transcription_models: Vec<&'a str>,
    /// `Settings::diarization_model` and the one of every pending or running job.
    pub diarization_models: Vec<&'a str>,
    /// A meeting is recording, so live translation may start.
    pub meeting_active: bool,
    /// Model files held by summaries and titles that are waiting or running. They keep the
    /// model they started with, so a later switch in Settings must not free it.
    pub reserved_models: Vec<&'a str>,
}

/// Every catalog file this module knows, with its kind.
fn catalog() -> Vec<(&'static str, ModelKind)> {
    let mut all: Vec<(&'static str, ModelKind)> = WHISPER_MODELS
        .iter()
        .map(|m| (m.file, ModelKind::Transcription))
        .collect();
    all.push((DEFAULT_VAD_MODEL, ModelKind::VoiceDetection));
    all.push((DEFAULT_DIAR_SEG_MODEL, ModelKind::Diarization));
    all.push((DEFAULT_DIAR_EMB_MODEL, ModelKind::Diarization));
    all.push((NEMOTRON_DIAR_MODEL, ModelKind::Diarization));
    all.extend(SUMMARY_MODELS.iter().map(|m| (m.file, ModelKind::Summary)));
    all.push((TRANSLATION_MODEL_FILE, ModelKind::Translation));
    all
}

fn catalog_file(file: &str) -> Option<&'static str> {
    catalog().into_iter().map(|(f, _)| f).find(|f| *f == file)
}

/// Partial download files of one model. `ensure_model` / `ensure_translation_model` write
/// `<stem>.part`, and `<stem>.copy` when they copy a model; the segmentation archive path writes
/// `.tar.bz2.part` and `.onnx.part`.
fn partial_files(models_dir: &Path, file: &str) -> Vec<PathBuf> {
    let dest = models_dir.join(file);
    let mut parts = vec![dest.with_extension("part"), dest.with_extension("copy")];
    if file == DEFAULT_DIAR_SEG_MODEL {
        parts.push(dest.with_extension("tar.bz2.part"));
        parts.push(dest.with_extension("onnx.part"));
    }
    parts
}

fn file_len(path: &Path) -> Option<u64> {
    fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

/// The catalog files the app needs now (see the module comment).
pub fn models_in_use(use_: &ModelUse<'_>, models_dir: &Path) -> BTreeSet<&'static str> {
    let mut in_use: BTreeSet<&'static str> = [
        DEFAULT_WHISPER_MODEL,
        DEFAULT_VAD_MODEL,
        DEFAULT_DIAR_SEG_MODEL,
        DEFAULT_DIAR_EMB_MODEL,
    ]
    .into_iter()
    .collect();
    in_use.insert(select_whisper_model(Some(use_.transcription_model)).file);
    for job_model in &use_.job_transcription_models {
        in_use.insert(select_whisper_model(Some(job_model)).file);
    }
    // The segmentation model above stays in any case: it steps in when Nemotron cannot be
    // downloaded (ADR-0070).
    if use_
        .diarization_models
        .iter()
        .any(|model| select_diarization_engine(model) == DiarizationEngine::Nemotron)
    {
        in_use.insert(NEMOTRON_DIAR_MODEL);
    }
    in_use.insert(
        select_summary_model_with(use_.summary_model, use_.total_memory_bytes, models_dir).file,
    );
    if let Some(m) = cached_summary_model(use_.summary_model, use_.total_memory_bytes, models_dir) {
        in_use.insert(m.file);
    }
    for reserved in &use_.reserved_models {
        if let Some((file, _)) = catalog().into_iter().find(|(f, _)| f == reserved) {
            in_use.insert(file);
        }
    }
    if use_.meeting_active {
        in_use.insert(TRANSLATION_MODEL_FILE);
    }
    in_use
}

/// Catalog models with bytes on disk, in catalog order.
pub fn list_stored_models(models_dir: &Path, in_use: &BTreeSet<&str>) -> Vec<StoredModel> {
    catalog()
        .into_iter()
        .filter_map(|(file, kind)| {
            let full = file_len(&models_dir.join(file));
            let partial: u64 = partial_files(models_dir, file)
                .iter()
                .filter_map(|p| file_len(p))
                .sum();
            let bytes = full.unwrap_or(0) + partial;
            (full.is_some() || partial > 0).then(|| StoredModel {
                file: file.to_string(),
                kind,
                bytes,
                complete: full.is_some(),
                in_use: in_use.contains(file),
            })
        })
        .collect()
}

/// Delete one unused model and its partial downloads. Returns the bytes freed.
///
/// Errors: `error.model.unknown` (not a catalog file), `error.model.in_use`,
/// `error.model.downloading` (its download holds the lock right now).
pub fn delete_stored_model(models_dir: &Path, file: &str, in_use: &BTreeSet<&str>) -> Result<u64> {
    let Some(file) = catalog_file(file) else {
        return Err(CoreError::Model(format!("error.model.unknown: {file}")));
    };
    if in_use.contains(file) {
        return Err(CoreError::Model(format!("error.model.in_use: {file}")));
    }
    // A running download holds this lock until it finishes. Do not wait for it (it can take
    // many minutes); refuse, and the user can try again once it is done.
    let lock = model_download_lock(&models_dir.join(file));
    let _guard = match lock.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err(CoreError::Model(format!("error.model.downloading: {file}")));
        }
    };
    let mut freed = 0;
    for path in std::iter::once(models_dir.join(file)).chain(partial_files(models_dir, file)) {
        let Some(len) = file_len(&path) else { continue };
        match fs::remove_file(&path) {
            Ok(()) => freed += len,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(CoreError::Io(e.to_string())),
        }
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{DEFAULT_SUMMARY_MODEL, FULL_WHISPER_MODEL, QWEN25_7B_SUMMARY_MODEL};

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("mojiroku-model-storage-{}-{n}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn put(&self, name: &str, len: usize) {
            fs::write(self.0.join(name), vec![0u8; len]).unwrap();
        }
        fn has(&self, name: &str) -> bool {
            self.0.join(name).exists()
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const NINE_B: &str = "Qwen3.5-9B-Q4_K_M.gguf";
    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn always_needed_models_are_in_use() {
        let dir = Dir::new();
        let in_use = models_in_use(&ModelUse::default(), &dir.0);
        for file in [
            DEFAULT_WHISPER_MODEL,
            DEFAULT_VAD_MODEL,
            DEFAULT_DIAR_SEG_MODEL,
            DEFAULT_DIAR_EMB_MODEL,
        ] {
            assert!(in_use.contains(file), "{file}");
        }
        assert!(!in_use.contains(FULL_WHISPER_MODEL));
        assert!(!in_use.contains(TRANSLATION_MODEL_FILE));
    }

    #[test]
    fn chosen_and_queued_transcription_models_are_in_use() {
        let dir = Dir::new();
        let chosen = ModelUse {
            transcription_model: FULL_WHISPER_MODEL,
            ..Default::default()
        };
        assert!(models_in_use(&chosen, &dir.0).contains(FULL_WHISPER_MODEL));
        let queued = ModelUse {
            job_transcription_models: vec![FULL_WHISPER_MODEL],
            ..Default::default()
        };
        assert!(models_in_use(&queued, &dir.0).contains(FULL_WHISPER_MODEL));
    }

    #[test]
    fn nemotron_is_in_use_unless_only_the_other_way_is_chosen_or_queued() {
        let dir = Dir::new();
        let in_use = |models: Vec<&str>| {
            let use_ = ModelUse {
                diarization_models: models,
                ..Default::default()
            };
            let in_use = models_in_use(&use_, &dir.0);
            assert!(in_use.contains(DEFAULT_DIAR_SEG_MODEL));
            in_use.contains(NEMOTRON_DIAR_MODEL)
        };
        // The empty value comes from settings and jobs that never made a choice.
        assert!(in_use(vec![""]));
        assert!(in_use(vec![NEMOTRON_DIAR_MODEL]));
        assert!(!in_use(vec![DEFAULT_DIAR_SEG_MODEL]));
        // Settings changed while a job with the earlier choice still waits.
        assert!(in_use(vec!["", DEFAULT_DIAR_SEG_MODEL]));
    }

    #[test]
    fn summary_model_in_use_follows_settings_and_cache() {
        let dir = Dir::new();
        // 16 GB Mac with 7B and 4B on disk: automatic choice keeps the smaller cached one.
        dir.put(QWEN25_7B_SUMMARY_MODEL, 3);
        dir.put(DEFAULT_SUMMARY_MODEL, 3);
        let auto = ModelUse {
            total_memory_bytes: Some(16 * GIB),
            ..Default::default()
        };
        let in_use = models_in_use(&auto, &dir.0);
        assert!(in_use.contains(DEFAULT_SUMMARY_MODEL));
        assert!(!in_use.contains(QWEN25_7B_SUMMARY_MODEL));

        // 9B chosen but not downloaded yet: 9B (next summary) and the cached fallback
        // (title generation) are both in use.
        let chosen = ModelUse {
            summary_model: Some(NINE_B),
            total_memory_bytes: Some(16 * GIB),
            ..Default::default()
        };
        let in_use = models_in_use(&chosen, &dir.0);
        assert!(in_use.contains(NINE_B));
        assert!(in_use.contains(DEFAULT_SUMMARY_MODEL));
        assert!(!in_use.contains(QWEN25_7B_SUMMARY_MODEL));
    }

    #[test]
    fn a_waiting_summary_keeps_its_model() {
        let dir = Dir::new();
        dir.put(DEFAULT_SUMMARY_MODEL, 2);
        dir.put(NINE_B, 3);
        // Settings now say 4B, but a summary queued with 9B has not run yet.
        let waiting = ModelUse {
            summary_model: Some(DEFAULT_SUMMARY_MODEL),
            total_memory_bytes: Some(16 * GIB),
            reserved_models: vec![NINE_B],
            ..Default::default()
        };
        assert!(models_in_use(&waiting, &dir.0).contains(NINE_B));
        let done = ModelUse {
            reserved_models: vec![],
            ..waiting
        };
        assert!(!models_in_use(&done, &dir.0).contains(NINE_B));
    }

    #[test]
    fn translation_model_is_in_use_during_a_meeting() {
        let dir = Dir::new();
        let meeting = ModelUse {
            meeting_active: true,
            ..Default::default()
        };
        assert!(models_in_use(&meeting, &dir.0).contains(TRANSLATION_MODEL_FILE));
    }

    #[test]
    fn lists_only_catalog_files_on_disk_with_partials() {
        let dir = Dir::new();
        dir.put(DEFAULT_WHISPER_MODEL, 10);
        dir.put("translation-Qwen3.5-9B-Q4_K_M.part", 4);
        dir.put("someone-else.gguf", 99);
        let in_use: BTreeSet<&str> = [DEFAULT_WHISPER_MODEL].into_iter().collect();
        let listed = list_stored_models(&dir.0, &in_use);
        assert_eq!(
            listed,
            vec![
                StoredModel {
                    file: DEFAULT_WHISPER_MODEL.into(),
                    kind: ModelKind::Transcription,
                    bytes: 10,
                    complete: true,
                    in_use: true,
                },
                StoredModel {
                    file: TRANSLATION_MODEL_FILE.into(),
                    kind: ModelKind::Translation,
                    bytes: 4,
                    complete: false,
                    in_use: false,
                },
            ]
        );
    }

    #[test]
    fn deletes_an_unused_model_and_its_partial_file() {
        let dir = Dir::new();
        dir.put(FULL_WHISPER_MODEL, 7);
        dir.put("ggml-large-v3-q5_0.part", 3);
        let freed = delete_stored_model(&dir.0, FULL_WHISPER_MODEL, &BTreeSet::new()).unwrap();
        assert_eq!(freed, 10);
        assert!(!dir.has(FULL_WHISPER_MODEL));
        assert!(!dir.has("ggml-large-v3-q5_0.part"));
    }

    #[test]
    fn deletes_a_partial_only_download() {
        let dir = Dir::new();
        dir.put("translation-Qwen3.5-9B-Q4_K_M.part", 5);
        dir.put("translation-Qwen3.5-9B-Q4_K_M.copy", 5);
        let freed = delete_stored_model(&dir.0, TRANSLATION_MODEL_FILE, &BTreeSet::new()).unwrap();
        assert_eq!(freed, 10);
        assert!(!dir.has("translation-Qwen3.5-9B-Q4_K_M.part"));
        assert!(!dir.has("translation-Qwen3.5-9B-Q4_K_M.copy"));
    }

    #[test]
    fn refuses_in_use_unknown_and_downloading_models() {
        let dir = Dir::new();
        dir.put(FULL_WHISPER_MODEL, 7);
        dir.put("notes.txt", 1);
        let in_use: BTreeSet<&str> = [FULL_WHISPER_MODEL].into_iter().collect();
        let err = delete_stored_model(&dir.0, FULL_WHISPER_MODEL, &in_use).unwrap_err();
        assert!(err.to_string().contains("error.model.in_use"), "{err}");
        assert!(dir.has(FULL_WHISPER_MODEL));

        for name in ["notes.txt", "../notes.txt", ""] {
            let err = delete_stored_model(&dir.0, name, &BTreeSet::new()).unwrap_err();
            assert!(err.to_string().contains("error.model.unknown"), "{err}");
        }
        assert!(dir.has("notes.txt"));

        let lock = model_download_lock(&dir.0.join(FULL_WHISPER_MODEL));
        let held = lock.lock().unwrap();
        let err = delete_stored_model(&dir.0, FULL_WHISPER_MODEL, &BTreeSet::new()).unwrap_err();
        assert!(err.to_string().contains("error.model.downloading"), "{err}");
        assert!(dir.has(FULL_WHISPER_MODEL));
        drop(held);
        delete_stored_model(&dir.0, FULL_WHISPER_MODEL, &BTreeSet::new()).unwrap();
    }
}
