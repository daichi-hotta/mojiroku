//! First-use downloads and cache (spec §10), including ggml models from ggerganov/whisper.cpp.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::{CoreError, Result};

mod storage;
pub use storage::{
    delete_stored_model, list_stored_models, models_in_use, ModelKind, ModelUse, StoredModel,
};

/// Default transcription model (large-v3-turbo q5_0, ~547 MiB).
pub const DEFAULT_WHISPER_MODEL: &str = "ggml-large-v3-turbo-q5_0.bin";

pub const FULL_WHISPER_MODEL: &str = "ggml-large-v3-q5_0.bin";

/// Cohere Transcribe 2.0 (2B, Apache-2.0), an offline choice on trial (ADR-0066).
pub const COHERE_MODEL: &str = "cohere-transcribe-2.0-Q4_K_M.gguf";

/// What runs a transcription model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TranscriptionEngine {
    /// whisper.cpp inside this process.
    Whisper,
    /// The separate `mojiroku-stt` program (ADR-0066). It cannot use the user's dictionary.
    Cohere,
}

/// Allowed offline transcription models: Whisper's, and Cohere's since ADR-0066.
/// Live transcription always uses turbo.
#[derive(Debug)]
pub struct WhisperModel {
    pub file: &'static str,
    pub label: &'static str,
    pub engine: TranscriptionEngine,
    /// Pinned Hugging Face revision, like [`SummaryModel`]'s.
    base_url: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
}

impl WhisperModel {
    /// A Whisper file outside the catalog, for developer tools. It has no hash and no download.
    pub fn custom(file: &'static str) -> Self {
        Self {
            file,
            label: "custom",
            engine: TranscriptionEngine::Whisper,
            base_url: WHISPER_BASE,
            size_bytes: 0,
            sha256: "",
        }
    }
}

pub const WHISPER_MODELS: &[WhisperModel] = &[
    WhisperModel {
        file: DEFAULT_WHISPER_MODEL,
        label: "Whisper large-v3-turbo q5_0",
        engine: TranscriptionEngine::Whisper,
        base_url: WHISPER_BASE,
        size_bytes: 574041195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
    WhisperModel {
        file: FULL_WHISPER_MODEL,
        label: "Whisper large-v3 q5_0",
        engine: TranscriptionEngine::Whisper,
        base_url: WHISPER_BASE,
        size_bytes: 1081140203,
        sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1",
    },
    WhisperModel {
        file: COHERE_MODEL,
        label: "Cohere Transcribe 2.0 Q4_K_M",
        engine: TranscriptionEngine::Cohere,
        base_url: COHERE_BASE,
        size_bytes: 1_404_711_296,
        sha256: "27ce7f9d9a69bf00353e8d69a17a4a79f070fad993a3e836ab76514589da8890",
    },
];

/// An explicit catalog choice wins; empty/unknown values always fall back to turbo.
/// Cached full-model weights never opt a user into the slower model automatically.
pub fn select_whisper_model(requested: Option<&str>) -> &'static WhisperModel {
    requested
        .and_then(|name| {
            WHISPER_MODELS
                .iter()
                .find(|model| model.file == name.trim())
        })
        .unwrap_or(&WHISPER_MODELS[0])
}

pub fn whisper_model_downloaded(model: &WhisperModel, models_dir: &Path) -> bool {
    fs::metadata(models_dir.join(model.file))
        .map(|metadata| metadata.is_file() && metadata.len() == model.size_bytes)
        .unwrap_or(false)
}

pub fn live_transcription_models_ready(models_dir: &Path) -> bool {
    whisper_model_downloaded(select_whisper_model(None), models_dir)
        && fs::metadata(models_dir.join(DEFAULT_VAD_MODEL))
            .map(|metadata| metadata.is_file() && metadata.len() > 0)
            .unwrap_or(false)
}

/// Default summary model.
///
/// Both the small-tier default and the fallback for model_for_tier. Medium and large moved to
/// Qwen3.5-9B on 2026-08-30 (ADR-0030). Small moved from Qwen2.5-7B to Qwen3.5-4B on 2026-09-23
/// (ADR-0044).
pub const DEFAULT_SUMMARY_MODEL: &str = "Qwen3.5-4B-Q4_K_M.gguf";

/// Former small-tier default. Keep cached copies and allow manual selection (ADR-0044).
pub const QWEN25_7B_SUMMARY_MODEL: &str = "Qwen2.5-7B-Instruct-Q4_K_M.gguf";

/// Silero VAD (ggml) suppresses Whisper hallucinations on silence.
pub const DEFAULT_VAD_MODEL: &str = "ggml-silero-v5.1.2.bin";
pub const VAD_MODEL_BYTES: u64 = 885_098;

/// Extracted pyannote segmentation-3.0 ONNX file (~6 MB, MIT). Replaced reverb-diarization-v1 on
/// 2026-08-21 due to its non-production license (ADR-0028). ADR-0009 coverage rewarded false
/// positives on silence. Against Silero on meeting A, recall/precision went from 98.1%/63.8% to
/// 94.7%/92.8%.
pub const DEFAULT_DIAR_SEG_MODEL: &str = "sherpa-pyannote-segmentation-3-0.onnx";
/// NeMo TitaNet-large ONNX embedding (101 MB) for Japanese speakers (ADR-0009).
pub const DEFAULT_DIAR_EMB_MODEL: &str = "nemo_titanet_large.onnx";

/// Nemotron 3 Diarization (OpenMDW-1.1), the default for up to eight speakers (ADR-0070). It
/// replaces the segmentation model; TitaNet still makes the voiceprints (ADR-0067).
pub const NEMOTRON_DIAR_MODEL: &str = "Nemotron-3-Diarization-Q8_0.gguf";
pub const NEMOTRON_DIAR_MODEL_BYTES: u64 = 108_664_384;

/// What tells the speakers apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiarizationEngine {
    /// pyannote segmentation and TitaNet clusters inside this process, for any number of speakers.
    Pyannote,
    /// The separate `mojiroku-stt` program, for up to eight speakers (ADR-0067).
    Nemotron,
}

/// Only the file name of the segmentation model selects the way for more than eight speakers.
/// Anything else, also the empty value of older settings and jobs, is Nemotron (ADR-0070).
pub fn select_diarization_engine(requested: &str) -> DiarizationEngine {
    match requested.trim() {
        DEFAULT_DIAR_SEG_MODEL => DiarizationEngine::Pyannote,
        _ => DiarizationEngine::Nemotron,
    }
}

// Pin downloads to commits. An upstream replacement on main breaks checksums permanently. Update
// revisions together with expected_sha256.
const WHISPER_BASE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/";
const COHERE_BASE: &str =
    "https://huggingface.co/handy-computer/cohere-transcribe-2.0-gguf/resolve/c5ee570b152bafdede71a08da15a10526d889209/";
const SUMMARY_BASE: &str =
    "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/8911e8a47f92bac19d6f5c64a2e2095bd2f7d031/";
const VAD_BASE: &str =
    "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/";
/// k2-fsa release with tar.bz2 segmentation and standalone ONNX embeddings.
const DIAR_SEG_ARCHIVE_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2";
const DIAR_EMB_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/nemo_en_titanet_large.onnx";

const NEMOTRON_DIAR_BASE: &str =
    "https://huggingface.co/handy-computer/Nemotron-3-Diarization-gguf/resolve/dfb4385f5adcd8a108821404b787dbf3835b4590/";

pub fn nemotron_diar_url() -> String {
    format!("{NEMOTRON_DIAR_BASE}{NEMOTRON_DIAR_MODEL}")
}

/// Standalone TitaNet ONNX URL for ensure_model.
pub fn diar_emb_url() -> &'static str {
    DIAR_EMB_URL
}

// Summary model tiers (Issue #30)

/// Summary model tier based on installed RAM.
///
/// The sidecar loads the entire model. Tiers limit its size alongside job serialization after
/// out-of-memory crashes on 16 GB machines (ADR-0021).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum SummaryTier {
    /// About 8 GB. Qwen3.5-4B since 2026-09-23 (ADR-0044).
    Small,
    /// About 16 GB.
    Medium,
    /// About 32 GB and above.
    Large,
}

/// Summary model source, checksum and tier.
///
/// Keep one record per model. Separate filename, source and hash constants can drift silently until
/// a user's download fails with checksum_mismatch.
pub struct SummaryModel {
    /// Local filename under models_dir.
    pub file: &'static str,
    /// Pinned Hugging Face URL. Changes on main would break checksum verification.
    base_url: &'static str,
    /// Expected SHA-256 from the LFS oid in Hugging Face paths-info.
    sha256: &'static str,
    /// Bytes to download again, displayed in Settings.
    pub size_bytes: u64,
    /// Candidate tier.
    pub tier: SummaryTier,
    /// Only licenses allowing commercial use (see NOTICE).
    pub license: &'static str,
    /// Pass --no-think for models that emit reasoning traces, such as Qwen3.
    ///
    /// This flag adds empty thinking tags to the prompt, changing wording even on non-reasoning
    /// models such as Qwen2.5. Decide per model.
    ///
    /// Without it, Qwen3.5-9B sent English reasoning to stdout in place of minutes (2026-08-30).
    pub thinking: bool,
    /// Eligible for distribution. Never select unapproved models.
    ///
    /// Keep candidates inactive until real-meeting validation. Approved models appear in Settings.
    pub adopted: bool,
    /// Automatic selection, at most one model per tier.
    ///
    /// Separate from adopted to allow manual-only choices such as 7B (ADR-0044). Fall back to
    /// DEFAULT_SUMMARY_MODEL when needed.
    pub tier_default: bool,
}

/// Summary model catalog.
///
/// Issue #4 compares quality and speed across 11 models and four tasks. Memory thresholds remain
/// provisional (Issue #30). Measure responsiveness alongside Whisper and diarization.
pub const SUMMARY_MODELS: &[SummaryModel] = &[
    // Small-tier default since 2026-09-23 (ADR-0044). Peak RSS 3.75 GB, 2.5 GB below 7B and ~1.8x
    // faster over 28 runs. Minutes scaled to 1,100 vs 410 characters on 28k input. ADR-0043 blocks
    // simplified Chinese. Missing headings were as frequent on 7B. Requires --no-think.
    SummaryModel {
        file: "Qwen3.5-4B-Q4_K_M.gguf",
        base_url: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/e87f176479d0855a907a41277aca2f8ee7a09523/",
        sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
        size_bytes: 2_740_937_888,
        tier: SummaryTier::Small,
        license: "apache-2.0",
        thinking: true,
        adopted: true,
        tier_default: true,
    },
    // Former small default until 2026-09-23. Available from cache or Settings only (ADR-0044). Peak
    // RSS 6.26 GB approaches 9B at 6.53 GB.
    SummaryModel {
        file: QWEN25_7B_SUMMARY_MODEL,
        base_url: SUMMARY_BASE,
        sha256: "65b8fcd92af6b4fefa935c625d1ac27ea29dcb6ee14589c55a8f115ceaaa1423",
        size_bytes: 4_683_074_240,
        tier: SummaryTier::Small,
        license: "apache-2.0",
        thinking: false,
        adopted: true,
        tier_default: false,
    },
    // Medium and large since real-meeting validation on 2026-08-30 (ADR-0030). For 27,947
    // characters, minutes grew from 410 characters in 8 lines to 1,351 in 23. Peak RSS rose just
    // 0.27 GB despite a 1 GB larger file. Requires --no-think
    //    to suppress English reasoning in output.
    SummaryModel {
        file: "Qwen3.5-9B-Q4_K_M.gguf",
        base_url: "https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/resolve/3885219b6810b007914f3a7950a8d1b469d598a5/",
        sha256: "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
        size_bytes: 5_680_522_464,
        tier: SummaryTier::Medium,
        license: "apache-2.0",
        thinking: true,
        adopted: true,
        tier_default: true,
    },
    // No 12B+ candidate. Only gemma-3-12b scored 0/14 but carries usage restrictions. No Apache-2.0
    // alternative found as of 2026-08-25.
];

const GIB: u64 = 1024 * 1024 * 1024;

/// Provisional medium threshold pending measurement (Issue #30).
pub const TIER_MEDIUM_MIN_BYTES: u64 = 16 * GIB;
/// Provisional large threshold.
pub const TIER_LARGE_MIN_BYTES: u64 = 32 * GIB;

// Check order at compile time. Reversed thresholds make Medium unreachable in tier_for_memory.
const _: () = assert!(TIER_MEDIUM_MIN_BYTES < TIER_LARGE_MIN_BYTES);

/// The most tokens that the local summary model reads and writes at once where memory or time is short.
pub const SHORT_SUMMARY_CONTEXT: u32 = 32_768;

/// The most tokens that the local summary model may read and write at once (ADR-0088).
///
/// The model needs 1 GB of memory for every 32,768 tokens. With less than 16 GB installed, or without a
/// GPU that surely holds the model, a longer meeting would fail or take over an hour.
pub fn max_summary_context(total_memory_bytes: Option<u64>, gpu_holds_model: bool) -> u32 {
    match tier_for_memory(total_memory_bytes) {
        SummaryTier::Medium | SummaryTier::Large if gpu_holds_model => 2 * SHORT_SUMMARY_CONTEXT,
        _ => SHORT_SUMMARY_CONTEXT,
    }
}

/// Choose a tier by installed memory.
///
/// Default to small on detection failure or outside macOS. Oversizing risks crashes (ADR-0021).
/// Users can raise a conservative choice in Settings.
pub fn tier_for_memory(total_memory_bytes: Option<u64>) -> SummaryTier {
    match total_memory_bytes {
        Some(b) if b >= TIER_LARGE_MIN_BYTES => SummaryTier::Large,
        Some(b) if b >= TIER_MEDIUM_MIN_BYTES => SummaryTier::Medium,
        _ => SummaryTier::Small,
    }
}

/// Find a catalog entry by filename, or None.
pub fn summary_model(file: &str) -> Option<&'static SummaryModel> {
    SUMMARY_MODELS.iter().find(|m| m.file == file)
}

/// Whether to pass --no-think.
///
/// Leave unknown models' prompts untouched. Visible reasoning is easier to detect than silent
/// output changes.
pub fn needs_no_think(file: &str) -> bool {
    summary_model(file).is_some_and(|m| m.thinking)
}

/// Default catalog entry. Tests guarantee exactly one.
fn default_summary_model() -> &'static SummaryModel {
    SUMMARY_MODELS
        .iter()
        .find(|m| m.file == DEFAULT_SUMMARY_MODEL)
        .expect("DEFAULT_SUMMARY_MODEL は SUMMARY_MODELS に載せる")
}

/// Model shipped for a tier.
///
/// Pick the highest tier_default at or below the memory limit. Exact matching would penalize larger
/// machines when their own tier has no model.
///
/// Fall back to DEFAULT_SUMMARY_MODEL to avoid deploying unvalidated candidates.
pub fn model_for_tier(tier: SummaryTier) -> &'static SummaryModel {
    SUMMARY_MODELS
        .iter()
        .filter(|m| m.adopted && m.tier_default && m.tier <= tier)
        .max_by_key(|m| m.tier)
        .unwrap_or_else(|| default_summary_model())
}

/// Choose a summary model, preferring cached files.
///
/// Check cache first to avoid silently replacing existing models or downloading gigabytes (Issue
/// #30). Switch explicitly in Settings.
pub fn select_summary_model(
    total_memory_bytes: Option<u64>,
    models_dir: &Path,
) -> &'static SummaryModel {
    let want = model_for_tier(tier_for_memory(total_memory_bytes));
    if cached(&models_dir.join(want.file)) {
        return want;
    }
    // If the tier choice is absent, prefer the smallest cached catalog entry for safety and
    // determinism.
    SUMMARY_MODELS
        .iter()
        .filter(|m| cached(&models_dir.join(m.file)))
        .min_by_key(|m| m.size_bytes)
        .unwrap_or(want)
}

/// Pick the summary model, honouring an explicit switch made in Settings.
///
/// `requested` is the Settings choice (`local_summary_model` in `settings.json`).
/// **Only adopted catalog entries are accepted.** Empty, unknown, or `adopted: false`
/// values fall through to the automatic choice ([`select_summary_model`]). This keeps a
/// hand-edited settings.json from shipping a model that has not passed the quality gate,
/// and keeps an old settings file with a since-removed model name from breaking anything.
///
/// An explicit choice **beats the cache**. With 7B on disk and 9B selected, 9B is
/// downloaded. That is what "switching is an explicit action in Settings" (ADR-0030)
/// means in practice; the UI shows the re-download size before the user picks.
pub fn select_summary_model_with(
    requested: Option<&str>,
    total_memory_bytes: Option<u64>,
    models_dir: &Path,
) -> &'static SummaryModel {
    if let Some(m) = requested.and_then(summary_model).filter(|m| m.adopted) {
        return m;
    }
    select_summary_model(total_memory_bytes, models_dir)
}

/// Whether the whole file is there, so that [`ensure_model`] downloads nothing.
pub fn summary_model_downloaded(model: &SummaryModel, models_dir: &Path) -> bool {
    fs::metadata(models_dir.join(model.file))
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() == model.size_bytes)
}

/// Offline-only selection for automatic titles (Issue #4).
///
/// Prefer the usual summary selection if present, then another cached catalog model, otherwise
/// None.
pub fn cached_summary_model(
    requested: Option<&str>,
    total_memory_bytes: Option<u64>,
    models_dir: &Path,
) -> Option<&'static SummaryModel> {
    let chosen = select_summary_model_with(requested, total_memory_bytes, models_dir);
    if cached(&models_dir.join(chosen.file)) {
        return Some(chosen);
    }
    let fallback = select_summary_model(total_memory_bytes, models_dir);
    cached(&models_dir.join(fallback.file)).then_some(fallback)
}

/// Transcription download URL.
pub fn whisper_model_url(file: &str) -> String {
    let model = WHISPER_MODELS.iter().find(|model| model.file == file);
    format!("{}{file}", model.map_or(WHISPER_BASE, |m| m.base_url))
}

/// Use the catalog's pinned revision or the default repository for unknown files.
pub fn summary_model_url(file: &str) -> String {
    match SUMMARY_MODELS.iter().find(|m| m.file == file) {
        Some(m) => format!("{}{}", m.base_url, m.file),
        None => format!("{SUMMARY_BASE}{file}"),
    }
}

/// VAD download URL (whisper-vad).
pub fn vad_model_url(file: &str) -> String {
    format!("{VAD_BASE}{file}")
}

/// Verify default SHA-256 on download to catch truncation or tampering. Rehashing 4.4 GB at startup
/// is too slow. Checked HF LFS paths-info and downloaded GitHub assets against local files on
/// 2026-07-05.
fn expected_sha256(model_file: &str) -> Option<&'static str> {
    if let Some(model) = WHISPER_MODELS.iter().find(|model| model.file == model_file) {
        return Some(model.sha256);
    }
    match model_file {
        DEFAULT_VAD_MODEL => {
            Some("29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf")
        }
        DEFAULT_DIAR_EMB_MODEL => {
            Some("d51abcf31717ef28162f26acb9d44dd4127c3d44c9b8624f699f3425daca8e77")
        }
        NEMOTRON_DIAR_MODEL => {
            Some("8bb6dbb3de10c94f2b413e83e0219f6a7c4a86e3a9be3074e2b46e17b9770028")
        }
        // Keep summary hashes in the catalog.
        f => SUMMARY_MODELS
            .iter()
            .find(|m| m.file == f)
            .map(|m| m.sha256),
    }
}

/// Verify the segmentation tar.bz2 hash before extraction.
const DIAR_SEG_ARCHIVE_SHA256: &str =
    "24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488";

/// Progress callback (downloaded bytes, optional total).
pub type ProgressFn<'a> = dyn Fn(u64, Option<u64>) + 'a;

/// Translation uses its own cache name and does not change summary-model selection.
pub const TRANSLATION_MODEL_FILE: &str = "translation-Qwen3.5-9B-Q4_K_M.gguf";
pub const TRANSLATION_MODEL_BYTES: u64 = 5_680_522_464;
const TRANSLATION_MODEL_URL: &str = "https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/resolve/3885219b6810b007914f3a7950a8d1b469d598a5/Qwen3.5-9B-Q4_K_M.gguf";
const TRANSLATION_MODEL_SHA256: &str =
    "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8";

/// Verify or download the translation model. Cancellation never installs a partial file.
pub fn ensure_translation_model(
    models_dir: &Path,
    on_progress: Option<&ProgressFn<'_>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf> {
    let lock = model_download_lock(&models_dir.join(TRANSLATION_MODEL_FILE));
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    translation_check_cancel(cancelled)?;
    fs::create_dir_all(models_dir).map_err(|e| CoreError::Io(e.to_string()))?;
    let dest = models_dir.join(TRANSLATION_MODEL_FILE);
    if translation_cache_valid(
        &dest,
        TRANSLATION_MODEL_BYTES,
        TRANSLATION_MODEL_SHA256,
        cancelled,
    )? {
        return Ok(dest);
    }
    if let Some(twin) = same_weights(TRANSLATION_MODEL_FILE) {
        if install_same_weights(
            &models_dir.join(twin),
            &dest,
            TRANSLATION_MODEL_BYTES,
            TRANSLATION_MODEL_SHA256,
            cancelled,
        )? {
            return Ok(dest);
        }
    }
    let tmp = dest.with_extension("part");
    download_resumable(
        TRANSLATION_MODEL_URL,
        &tmp,
        &dest,
        TRANSLATION_MODEL_BYTES,
        TRANSLATION_MODEL_SHA256,
        on_progress,
        cancelled,
    )?;
    Ok(dest)
}

/// The other catalog file with the same content. The translation model and the 9B summary model
/// are one download under two names (ADR-0037), so the app copies
/// a complete one and does not fetch the other.
fn same_weights(file: &str) -> Option<&'static str> {
    let twin = SUMMARY_MODELS
        .iter()
        .find(|m| m.sha256 == TRANSLATION_MODEL_SHA256)?
        .file;
    match file {
        TRANSLATION_MODEL_FILE => Some(twin),
        f if f == twin => Some(TRANSLATION_MODEL_FILE),
        _ => None,
    }
}

/// Installs a copy of `twin` as `dest` without the network and says whether it did. The copy has
/// its own name until its digest is checked. A twin that is missing, damaged or unreadable, or a
/// copy that fails, therefore leaves the partial download as it was, and the caller resumes it.
/// On APFS `fs::copy` makes a clone, which takes no more space.
fn install_same_weights(
    twin: &Path,
    dest: &Path,
    expected_bytes: u64,
    expected_hash: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<bool> {
    let copy = dest.with_extension("copy");
    // A clone needs a free name, and a stopped app can leave an old copy.
    let _ = fs::remove_file(&copy);
    let installed = fs::metadata(twin).is_ok_and(|m| m.is_file() && m.len() == expected_bytes)
        && fs::copy(twin, &copy).is_ok()
        && translation_cache_valid(&copy, expected_bytes, expected_hash, cancelled)
            .unwrap_or(false)
        && fs::rename(&copy, dest).is_ok();
    if installed {
        let _ = fs::remove_file(dest.with_extension("part"));
    } else {
        let _ = fs::remove_file(&copy);
        translation_check_cancel(cancelled)?;
    }
    Ok(installed)
}

// All download callers share ownership of each cache path, including background jobs.
fn model_download_lock(path: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    use std::sync::{Arc, Mutex, OnceLock, Weak};
    type LockMap = std::collections::HashMap<PathBuf, Weak<Mutex<()>>>;
    static LOCKS: OnceLock<Mutex<LockMap>> = OnceLock::new();
    let mut locks = LOCKS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(path).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(path.to_owned(), Arc::downgrade(&lock));
    lock
}

// Only resume against the pinned model URL; validate the full digest before installation.
fn download_resumable(
    url: &str,
    tmp: &Path,
    dest: &Path,
    expected_bytes: u64,
    expected_hash: &str,
    on_progress: Option<&ProgressFn<'_>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    translation_check_cancel(cancelled)?;
    let mut offset = fs::metadata(tmp).map(|m| m.len()).unwrap_or(0);
    if offset == expected_bytes
        && translation_cache_valid(tmp, expected_bytes, expected_hash, cancelled)?
    {
        fs::rename(tmp, dest).map_err(|e| CoreError::Io(e.to_string()))?;
        return Ok(());
    }
    if offset >= expected_bytes {
        fs::remove_file(tmp).map_err(|e| CoreError::Io(e.to_string()))?;
        offset = 0;
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(30))
        .build();
    let mut request = agent.get(url).set("Accept-Encoding", "identity");
    if offset > 0 {
        request = request.set("Range", &format!("bytes={offset}-"));
    }
    let response = request
        .call()
        .map_err(|e| CoreError::Model(download_error_key("model", &e.to_string())))?;
    match response.status() {
        200 => offset = 0, // A server may ignore Range. Never append its complete response.
        206 => {
            let expected = format!("bytes {offset}-{}/{expected_bytes}", expected_bytes - 1);
            if response.header("Content-Range") != Some(expected.as_str()) {
                return Err(CoreError::Model(
                    "invalid model download Content-Range".into(),
                ));
            }
        }
        _ => {
            return Err(CoreError::Model(
                "unexpected model download response".into(),
            ))
        }
    }
    if let Some(length) = response.header("Content-Length") {
        if length.parse::<u64>().ok() != Some(expected_bytes - offset) {
            return Err(CoreError::Model(
                "invalid model download Content-Length".into(),
            ));
        }
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(offset == 0)
        .append(offset > 0)
        .open(tmp)
        .map_err(|e| CoreError::Io(e.to_string()))?;
    let mut reader = response.into_reader();
    let mut downloaded = offset;
    if let Some(report) = on_progress {
        report(downloaded, Some(expected_bytes));
    }
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        translation_check_cancel(cancelled)?;
        let n = match reader.read(&mut buffer) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            result => result.map_err(|e| CoreError::Io(e.to_string()))?,
        };
        translation_check_cancel(cancelled)?;
        if n == 0 {
            break;
        }
        if n as u64 > expected_bytes.saturating_sub(downloaded) {
            drop(file);
            let _ = fs::remove_file(tmp);
            return Err(CoreError::Model(
                "translation model exceeds expected size".into(),
            ));
        }
        file.write_all(&buffer[..n])
            .map_err(|e| CoreError::Io(e.to_string()))?;
        downloaded += n as u64;
        if let Some(report) = on_progress {
            report(downloaded, Some(expected_bytes));
        }
    }
    file.sync_all().map_err(|e| CoreError::Io(e.to_string()))?;
    drop(file);
    if downloaded != expected_bytes {
        return Err(CoreError::Model("error.model.download_incomplete".into()));
    }
    if !translation_cache_valid(tmp, expected_bytes, expected_hash, cancelled)? {
        let _ = fs::remove_file(tmp);
        return Err(CoreError::Model("error.model.checksum_mismatch".into()));
    }
    translation_check_cancel(cancelled)?;
    fs::rename(tmp, dest).map_err(|e| CoreError::Io(e.to_string()))?;
    Ok(())
}

fn translation_check_cancel(cancelled: &dyn Fn() -> bool) -> Result<()> {
    if cancelled() {
        Err(CoreError::Model("translation.cancelled".into()))
    } else {
        Ok(())
    }
}

fn translation_cache_valid(
    path: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<bool> {
    translation_check_cancel(cancelled)?;
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(CoreError::Io(e.to_string())),
    };
    // Inspect the opened file, then count the bytes read as well: metadata alone
    // cannot establish integrity if a cache file changes during verification.
    let metadata = file.metadata().map_err(|e| CoreError::Io(e.to_string()))?;
    if !metadata.is_file() || metadata.len() != expected_bytes {
        return Ok(false);
    }
    let (bytes, hash) = copy_translation_stream(
        &mut file,
        &mut std::io::sink(),
        expected_bytes,
        None,
        cancelled,
    )?;
    Ok(bytes == expected_bytes && hash.eq_ignore_ascii_case(expected_sha256))
}

fn copy_translation_stream(
    reader: &mut impl Read,
    writer: &mut impl Write,
    expected_bytes: u64,
    on_progress: Option<&ProgressFn<'_>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(u64, String)> {
    let mut hasher = Sha256::new();
    let mut downloaded = 0_u64;
    let mut buf = [0_u8; 64 * 1024];
    loop {
        translation_check_cancel(cancelled)?;
        let n = match reader.read(&mut buf) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(CoreError::Io(e.to_string())),
        };
        // Cancellation during a blocking read (including EOF) must not install
        // the file or report the cached model as ready.
        translation_check_cancel(cancelled)?;
        if n == 0 {
            break;
        }
        if n as u64 > expected_bytes.saturating_sub(downloaded) {
            return Err(CoreError::Model(
                "translation model exceeds expected size".into(),
            ));
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| CoreError::Io(e.to_string()))?;
        downloaded += n as u64;
        hasher.update(&buf[..n]);
        if let Some(cb) = on_progress {
            cb(downloaded, Some(expected_bytes));
        }
    }
    Ok((downloaded, format!("{:x}", hasher.finalize())))
}

/// Prepare live transcription independently of the offline model choice.
pub fn ensure_live_transcription_models(
    models_dir: &Path,
    on_progress: Option<&ProgressFn<'_>>,
) -> Result<()> {
    ensure_model(
        DEFAULT_WHISPER_MODEL,
        &whisper_model_url(DEFAULT_WHISPER_MODEL),
        models_dir,
        on_progress,
    )?;
    ensure_model(
        DEFAULT_VAD_MODEL,
        &vad_model_url(DEFAULT_VAD_MODEL),
        models_dir,
        on_progress,
    )?;
    Ok(())
}

/// Treat an existing nonempty destination as cached.
fn cached(dest: &Path) -> bool {
    dest.exists() && fs::metadata(dest).map(|m| m.len() > 0).unwrap_or(false)
}

/// Map download failures to stable frontend keys. Shared downloads stream to a temporary file for
/// the caller to rename or extract. I/O errors remain CoreError::Io.
///
/// Distinguish certificate failures from connectivity issues. TLS inspection by proxies, VPNs or
/// security tools can fail even on a healthy network (Issue #31).
fn download_error_key(req_err_label: &str, err: &str) -> String {
    let lower = err.to_ascii_lowercase();
    let key = if lower.contains("certificate")
        || lower.contains("unknownissuer")
        || lower.contains("tls connection init failed")
    {
        "error.model.download_tls"
    } else {
        "error.model.download"
    };
    format!("{key}: {req_err_label}: {err}")
}

fn download_to_file(
    url: &str,
    tmp: &Path,
    req_err_label: &str,
    expected_sha256: Option<&str>,
    on_progress: Option<&ProgressFn<'_>>,
) -> Result<()> {
    // ureq follows redirects from HF to the CDN.
    let resp = ureq::get(url)
        .call()
        .map_err(|e| CoreError::Model(download_error_key(req_err_label, &e.to_string())))?;
    let total: Option<u64> = resp.header("Content-Length").and_then(|s| s.parse().ok());

    let mut file = fs::File::create(tmp).map_err(|e| CoreError::Io(e.to_string()))?;
    let mut reader = resp.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| CoreError::Io(e.to_string()))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| CoreError::Io(e.to_string()))?;
        hasher.update(&buf[..n]);
        downloaded += n as u64;
        if let Some(cb) = on_progress {
            cb(downloaded, total);
        }
    }
    file.flush().ok();
    drop(file);
    verify_download(
        tmp,
        downloaded,
        total,
        &format!("{:x}", hasher.finalize()),
        expected_sha256,
        req_err_label,
    )
}

/// Remove failed temporary files before rename. Check size because interrupted transfers can look
/// like clean EOF.
///   Caching a truncated model otherwise requires manual recovery.
/// SHA-256 detects upstream replacement, tampering or corruption even with pinned URLs.
fn verify_download(
    tmp: &Path,
    downloaded: u64,
    total: Option<u64>,
    actual_sha256: &str,
    expected_sha256: Option<&str>,
    req_err_label: &str,
) -> Result<()> {
    if let Some(total) = total {
        if downloaded != total {
            let _ = fs::remove_file(tmp);
            return Err(CoreError::Model(format!(
                "error.model.download_incomplete: {req_err_label}: {downloaded}/{total} bytes"
            )));
        }
    }
    if let Some(expected) = expected_sha256 {
        if !actual_sha256.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(tmp);
            return Err(CoreError::Model(format!(
                "error.model.checksum_mismatch: {req_err_label}: got {actual_sha256}"
            )));
        }
    }
    Ok(())
}

/// Return the cached path or download from Hugging Face.
pub fn ensure_model(
    model_file: &str,
    url: &str,
    models_dir: &Path,
    on_progress: Option<&ProgressFn<'_>>,
) -> Result<PathBuf> {
    let lock = model_download_lock(&models_dir.join(model_file));
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    fs::create_dir_all(models_dir).map_err(|e| CoreError::Io(e.to_string()))?;
    let dest = models_dir.join(model_file);
    let catalog_bytes = WHISPER_MODELS
        .iter()
        .find(|model| model.file == model_file)
        .map(|model| model.size_bytes)
        .or_else(|| summary_model(model_file).map(|model| model.size_bytes))
        .or_else(|| (model_file == DEFAULT_VAD_MODEL).then_some(VAD_MODEL_BYTES))
        .or_else(|| (model_file == NEMOTRON_DIAR_MODEL).then_some(NEMOTRON_DIAR_MODEL_BYTES));
    let downloaded = catalog_bytes
        .map(|size| fs::metadata(&dest).is_ok_and(|m| m.is_file() && m.len() == size))
        .unwrap_or_else(|| cached(&dest));
    if downloaded {
        return Ok(dest);
    }
    let tmp = dest.with_extension("part");
    if let (Some(bytes), Some(hash)) = (catalog_bytes, expected_sha256(model_file)) {
        if let Some(twin) = same_weights(model_file) {
            if install_same_weights(&models_dir.join(twin), &dest, bytes, hash, &|| false)? {
                return Ok(dest);
            }
        }
        download_resumable(url, &tmp, &dest, bytes, hash, on_progress, &|| false)?;
        return Ok(dest);
    }
    download_to_file(
        url,
        &tmp,
        "download request",
        expected_sha256(model_file),
        on_progress,
    )?;
    fs::rename(&tmp, &dest).map_err(|e| CoreError::Io(e.to_string()))?;
    Ok(dest)
}

/// Cache the f32 model.onnx from k2-fsa's tar.bz2 as DEFAULT_DIAR_SEG_MODEL. Standalone TitaNet
/// uses ensure_model.
pub fn ensure_diar_seg_model(
    models_dir: &Path,
    on_progress: Option<&ProgressFn<'_>>,
) -> Result<PathBuf> {
    fs::create_dir_all(models_dir).map_err(|e| CoreError::Io(e.to_string()))?;
    let dest = models_dir.join(DEFAULT_DIAR_SEG_MODEL);
    if cached(&dest) {
        return Ok(dest);
    }

    // Download and verify the temporary archive before extraction.
    let archive = dest.with_extension("tar.bz2.part");
    download_to_file(
        DIAR_SEG_ARCHIVE_URL,
        &archive,
        "diar seg download",
        Some(DIAR_SEG_ARCHIVE_SHA256),
        on_progress,
    )?;

    // Decompress and select /model.onnx, excluding int8.
    let f = fs::File::open(&archive).map_err(|e| CoreError::Io(e.to_string()))?;
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(f));
    let entries = tar
        .entries()
        .map_err(|e| CoreError::Model(format!("diar seg tar: {e}")))?;
    let tmp = dest.with_extension("onnx.part");
    let mut found = false;
    for entry in entries {
        let mut entry = entry.map_err(|e| CoreError::Model(format!("diar seg entry: {e}")))?;
        let path = entry
            .path()
            .map_err(|e| CoreError::Model(format!("diar seg path: {e}")))?
            .into_owned();
        if path.file_name().and_then(|s| s.to_str()) == Some("model.onnx") {
            let mut w = fs::File::create(&tmp).map_err(|e| CoreError::Io(e.to_string()))?;
            std::io::copy(&mut entry, &mut w).map_err(|e| CoreError::Io(e.to_string()))?;
            w.flush().ok();
            found = true;
            break;
        }
    }
    let _ = fs::remove_file(&archive);
    if !found {
        let _ = fs::remove_file(&tmp);
        return Err(CoreError::Model(
            "diar seg: model.onnx not found in archive".into(),
        ));
    }
    fs::rename(&tmp, &dest).map_err(|e| CoreError::Io(e.to_string()))?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known SHA-256 vector for abc.
    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    struct TranslationTestDir(PathBuf);

    impl TranslationTestDir {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "mojiroku-translation-test-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TranslationTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn translation_cache_checks_size_and_digest() {
        let dir = TranslationTestDir::new();
        let dest = dir.0.join("model.gguf");
        fs::write(&dest, b"abc").unwrap();
        assert!(translation_cache_valid(&dest, 3, ABC_SHA256, &|| false).unwrap());
        fs::write(&dest, b"bad").unwrap();
        assert!(!translation_cache_valid(&dest, 3, ABC_SHA256, &|| false).unwrap());
        fs::write(&dest, b"a").unwrap();
        assert!(!translation_cache_valid(&dest, 3, ABC_SHA256, &|| false).unwrap());
        assert!(translation_cache_valid(&dest, 3, ABC_SHA256, &|| true).is_err());
    }

    fn http_fixture(response: String) -> (String, std::thread::JoinHandle<String>) {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") {
                assert_eq!(stream.read(&mut byte).unwrap(), 1);
                request.push(byte[0]);
            }
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8(request).unwrap()
        });
        (url, handle)
    }

    #[test]
    fn interrupted_model_download_resumes_only_the_missing_bytes() {
        let dir = TranslationTestDir::new();
        let tmp = dir.0.join("resume.part");
        let dest = dir.0.join("model.gguf");
        let hash = format!("{:x}", Sha256::digest(b"abcdef"));
        let (url, server) = http_fixture(
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc".into(),
        );
        assert!(download_resumable(&url, &tmp, &dest, 6, &hash, None, &|| false).is_err());
        assert!(!server.join().unwrap().to_lowercase().contains("range:"));
        assert_eq!(fs::read(&tmp).unwrap(), b"abc");
        assert!(!dest.exists());
        let (url, server) = http_fixture("HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 3-5/6\r\nConnection: close\r\n\r\ndef".into());
        download_resumable(&url, &tmp, &dest, 6, &hash, None, &|| false).unwrap();
        assert!(server
            .join()
            .unwrap()
            .to_lowercase()
            .contains("range: bytes=3-"));
        assert_eq!(fs::read(dest).unwrap(), b"abcdef");
        assert!(!tmp.exists());
    }

    /// The translation model and the 9B summary model are the same file (ADR-0037).
    #[test]
    fn the_same_weights_are_copied_and_not_downloaded_again() {
        assert_eq!(
            same_weights(TRANSLATION_MODEL_FILE),
            Some("Qwen3.5-9B-Q4_K_M.gguf")
        );
        assert_eq!(
            same_weights("Qwen3.5-9B-Q4_K_M.gguf"),
            Some(TRANSLATION_MODEL_FILE)
        );
        assert_eq!(same_weights(DEFAULT_WHISPER_MODEL), None);
        assert_eq!(same_weights(DEFAULT_SUMMARY_MODEL), None);

        let dir = TranslationTestDir::new();
        let twin = dir.0.join("summary.gguf");
        let tmp = dir.0.join("translation.part");
        let dest = dir.0.join("translation.gguf");
        fs::write(&twin, b"abc").unwrap();
        fs::write(&tmp, b"a").unwrap();
        assert!(install_same_weights(&twin, &dest, 3, ABC_SHA256, &|| false).unwrap());
        assert_eq!(fs::read(&dest).unwrap(), b"abc");
        assert_eq!(fs::read(&twin).unwrap(), b"abc");
        assert!(!tmp.exists());
    }

    #[test]
    fn a_twin_that_cannot_be_used_leaves_the_partial_download() {
        let dir = TranslationTestDir::new();
        let twin = dir.0.join("summary.gguf");
        let tmp = dir.0.join("translation.part");
        let copy = dir.0.join("translation.copy");
        let dest = dir.0.join("translation.gguf");
        fs::write(&tmp, b"a").unwrap();
        let install = |cancelled: &dyn Fn() -> bool| {
            install_same_weights(&twin, &dest, 3, ABC_SHA256, cancelled)
        };
        assert!(!install(&|| false).unwrap(), "missing");
        fs::write(&twin, b"bad").unwrap();
        assert!(!install(&|| false).unwrap(), "damaged");
        assert!(!copy.exists());
        fs::write(&twin, b"abc").unwrap();
        assert!(install(&|| true).is_err(), "cancelled");
        assert!(!copy.exists());
        fs::create_dir(&copy).unwrap();
        assert!(!install(&|| false).unwrap(), "the copy fails");
        assert!(!dest.exists());
        assert_eq!(fs::read(&tmp).unwrap(), b"a");
    }

    #[test]
    fn ignored_range_restarts_cleanly_without_appending_the_full_response() {
        let dir = TranslationTestDir::new();
        let tmp = dir.0.join("resume.part");
        let dest = dir.0.join("model.gguf");
        fs::write(&tmp, b"x").unwrap();
        let (url, server) = http_fixture(
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc".into(),
        );
        download_resumable(&url, &tmp, &dest, 3, ABC_SHA256, None, &|| false).unwrap();
        assert!(server
            .join()
            .unwrap()
            .to_lowercase()
            .contains("range: bytes=1-"));
        assert_eq!(fs::read(dest).unwrap(), b"abc");
    }

    #[test]
    fn malformed_range_preserves_partial_and_never_installs() {
        let dir = TranslationTestDir::new();
        let tmp = dir.0.join("resume.part");
        let dest = dir.0.join("model.gguf");
        for range in ["bytes 0-1/3", "bytes 1-2/4", "bytes 1-1/3", "nonsense"] {
            fs::write(&tmp, b"a").unwrap();
            let (url, server) = http_fixture(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: 2\r\nContent-Range: {range}\r\nConnection: close\r\n\r\nbc"));
            assert!(download_resumable(&url, &tmp, &dest, 3, ABC_SHA256, None, &|| false).is_err());
            server.join().unwrap();
            assert_eq!(fs::read(&tmp).unwrap(), b"a");
            assert!(!dest.exists());
        }
    }

    #[test]
    fn resumed_corrupt_prefix_fails_full_integrity_and_discards_partial() {
        let dir = TranslationTestDir::new();
        let tmp = dir.0.join("resume.part");
        let dest = dir.0.join("model.gguf");
        fs::write(&tmp, b"x").unwrap();
        fs::write(&dest, b"previous cache").unwrap();
        let (url, server) = http_fixture("HTTP/1.1 206 Partial Content\r\nContent-Length: 2\r\nContent-Range: bytes 1-2/3\r\nConnection: close\r\n\r\nbc".into());
        assert!(
            download_resumable(&url, &tmp, &dest, 3, ABC_SHA256, None, &|| false)
                .unwrap_err()
                .to_string()
                .contains("checksum_mismatch")
        );
        server.join().unwrap();
        assert!(!tmp.exists());
        assert_eq!(fs::read(dest).unwrap(), b"previous cache");
    }

    #[test]
    fn cancellation_preserves_partial_for_the_next_application_run() {
        let dir = TranslationTestDir::new();
        let tmp = dir.0.join("resume.part");
        let dest = dir.0.join("model.gguf");
        let cancelled = std::cell::Cell::new(false);
        let (url, server) = http_fixture(
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc".into(),
        );
        assert!(download_resumable(
            &url,
            &tmp,
            &dest,
            3,
            ABC_SHA256,
            Some(&|done, _| if done > 0 {
                cancelled.set(true);
            }),
            &|| cancelled.get()
        )
        .is_err());
        server.join().unwrap();
        assert_eq!(fs::read(&tmp).unwrap(), b"abc");
        assert!(!dest.exists());
        // A complete retained partial is verified and installed without an HTTP request.
        download_resumable(
            "http://127.0.0.1:0",
            &tmp,
            &dest,
            3,
            ABC_SHA256,
            None,
            &|| false,
        )
        .unwrap();
        assert_eq!(fs::read(dest).unwrap(), b"abc");
    }

    #[test]
    fn all_callers_for_a_model_share_the_same_download_lock() {
        let a = model_download_lock(Path::new("same-model"));
        let b = model_download_lock(Path::new("same-model"));
        let other = model_download_lock(Path::new("other-model"));
        let _guard = a.lock().unwrap();
        assert!(b.try_lock().is_err());
        assert!(other.try_lock().is_ok());
    }

    /// Use the exact certificate error from Issue #31 to avoid misleading network advice.
    #[test]
    fn certificate_failures_get_their_own_error_key() {
        let reported = "Connection Failed: tls connection init failed: \
                        invalid peer certificate: UnknownIssuer";
        assert!(
            download_error_key("download request", reported)
                .starts_with("error.model.download_tls:"),
            "報告された証明書エラーが download_tls に振り分けられていない"
        );

        // Accept spelling and case variations.
        for s in [
            "invalid peer certificate: UnknownIssuer",
            "TLS connection init failed",
            "certificate verify failed",
        ] {
            assert!(
                download_error_key("l", s).starts_with("error.model.download_tls:"),
                "{s} が download_tls に振り分けられていない"
            );
        }

        // Other errors keep the original key.
        for s in [
            "Connection Failed: dns error",
            "io: timed out",
            "status code 503",
        ] {
            assert!(
                download_error_key("l", s).starts_with("error.model.download:"),
                "{s} が誤って download_tls に振り分けられた"
            );
        }

        // Preserve the diagnostic message.
        assert!(download_error_key("download request", reported).contains("UnknownIssuer"));
    }

    fn tmp_file(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(name);
        fs::write(&p, b"abc").unwrap();
        p
    }

    #[test]
    fn verify_download_accepts_matching_size_and_hash() {
        let p = tmp_file("mojiroku-verify-ok.part");
        assert!(verify_download(&p, 3, Some(3), ABC_SHA256, Some(ABC_SHA256), "t").is_ok());
        // Accept uppercase expected hashes.
        let upper = ABC_SHA256.to_uppercase();
        assert!(verify_download(&p, 3, Some(3), ABC_SHA256, Some(&upper), "t").is_ok());
        // Leave successful downloads for the caller to rename.
        assert!(p.exists());
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn verify_download_rejects_truncated_and_removes_tmp() {
        let p = tmp_file("mojiroku-verify-trunc.part");
        let err = verify_download(&p, 3, Some(10), ABC_SHA256, None, "t").unwrap_err();
        assert!(err.to_string().contains("error.model.download_incomplete"));
        assert!(!p.exists(), "截断検出時は tmp を削除する");
    }

    #[test]
    fn verify_download_rejects_hash_mismatch_and_removes_tmp() {
        let p = tmp_file("mojiroku-verify-hash.part");
        let err = verify_download(&p, 3, Some(3), ABC_SHA256, Some("deadbeef"), "t").unwrap_err();
        assert!(err.to_string().contains("error.model.checksum_mismatch"));
        assert!(!p.exists(), "ハッシュ不一致時は tmp を削除する");
    }

    #[test]
    fn verify_download_skips_checks_when_unknown() {
        // Unknown models without Content-Length or hash retain the previous behavior.
        let p = tmp_file("mojiroku-verify-skip.part");
        assert!(verify_download(&p, 3, None, ABC_SHA256, None, "t").is_ok());
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn default_models_have_expected_hashes() {
        for f in [
            DEFAULT_WHISPER_MODEL,
            DEFAULT_SUMMARY_MODEL,
            DEFAULT_VAD_MODEL,
            DEFAULT_DIAR_EMB_MODEL,
        ] {
            let h = expected_sha256(f).expect("既定モデルには期待ハッシュを定義する");
            assert_eq!(h.len(), 64, "{f}: SHA-256 hex は 64 桁");
        }
        assert_eq!(DIAR_SEG_ARCHIVE_SHA256.len(), 64);
        // URLs must pin revisions and avoid main.
        for base in [WHISPER_BASE, SUMMARY_BASE, VAD_BASE] {
            assert!(
                !base.contains("/resolve/main/"),
                "{base} はリビジョン固定にする"
            );
        }
    }

    // Summary model tiers (Issue #30)

    /// Compare against literal pre-refactor URLs and hashes. Reading both sides from the catalog
    /// would hide drift.
    #[test]
    fn summary_registry_preserves_the_current_download() {
        assert_eq!(
            summary_model_url(QWEN25_7B_SUMMARY_MODEL),
            "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/\
             8911e8a47f92bac19d6f5c64a2e2095bd2f7d031/Qwen2.5-7B-Instruct-Q4_K_M.gguf"
        );
        assert_eq!(
            expected_sha256(QWEN25_7B_SUMMARY_MODEL),
            Some("65b8fcd92af6b4fefa935c625d1ac27ea29dcb6ee14589c55a8f115ceaaa1423")
        );
        // The small-tier default since ADR-0044; same pinned revision as the 8/30 gate.
        assert_eq!(
            summary_model_url(DEFAULT_SUMMARY_MODEL),
            "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/\
             e87f176479d0855a907a41277aca2f8ee7a09523/Qwen3.5-4B-Q4_K_M.gguf"
        );
        assert_eq!(
            expected_sha256(DEFAULT_SUMMARY_MODEL),
            Some("00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4")
        );
        // Unknown files still use the default repository.
        assert_eq!(
            summary_model_url("whatever.gguf"),
            format!("{SUMMARY_BASE}whatever.gguf")
        );
    }

    /// Validate catalog entries before mismatches break downloads for users.
    #[test]
    fn summary_registry_rows_are_wellformed() {
        assert!(!SUMMARY_MODELS.is_empty());
        for m in SUMMARY_MODELS {
            assert_eq!(m.sha256.len(), 64, "{}: SHA-256 hex は 64 桁", m.file);
            assert!(
                m.sha256.chars().all(|c| c.is_ascii_hexdigit()),
                "{}: SHA-256 が 16 進でない",
                m.file
            );
            assert!(
                !m.base_url.contains("/resolve/main/"),
                "{}: DL 元はリビジョン固定にする（main だと上流差し替えで恒久的に失敗する）",
                m.file
            );
            assert!(
                m.base_url.ends_with('/'),
                "{}: base_url は / で終える",
                m.file
            );
            assert!(
                m.file.ends_with(".gguf"),
                "{}: 単一ファイル GGUF のみ",
                m.file
            );
            assert!(m.size_bytes > 0, "{}: サイズは設定 UI が使う", m.file);
            assert!(
                matches!(m.license, "apache-2.0" | "mit"),
                "{}: 利用者の商用利用を妨げないライセンスだけを載せる（{} は条文を読んでから）",
                m.file,
                m.license
            );
        }
        // The fallback must be a catalog default eligible for automatic selection.
        let d = default_summary_model();
        assert!(d.adopted, "既定モデルが adopted=false だと落とし先が消える");
        assert!(d.tier_default, "既定モデルが自動選択に使われない");
        // Only approved models qualify.
        for m in SUMMARY_MODELS {
            assert!(
                !m.tier_default || m.adopted,
                "{}: 未採用なのに自動選択される",
                m.file
            );
        }
    }

    /// Pin boundary inclusivity even while thresholds are provisional.
    #[test]
    fn tier_boundaries_are_inclusive_lower_bounds() {
        let cases = [
            (Some(8 * GIB), SummaryTier::Small),
            (Some(TIER_MEDIUM_MIN_BYTES - 1), SummaryTier::Small),
            (Some(TIER_MEDIUM_MIN_BYTES), SummaryTier::Medium),
            (Some(TIER_LARGE_MIN_BYTES - 1), SummaryTier::Medium),
            (Some(TIER_LARGE_MIN_BYTES), SummaryTier::Large),
            (Some(128 * GIB), SummaryTier::Large),
        ];
        for (mem, want) in cases {
            assert_eq!(tier_for_memory(mem), want, "メモリ {mem:?} の段が違う");
        }
    }

    #[test]
    fn only_a_mac_with_enough_memory_reads_twice_as_much_at_once() {
        assert_eq!(
            max_summary_context(Some(TIER_MEDIUM_MIN_BYTES), true),
            65_536
        );
        assert_eq!(
            max_summary_context(Some(TIER_LARGE_MIN_BYTES), true),
            65_536
        );
        assert_eq!(max_summary_context(Some(8 * GIB), true), 32_768);
        assert_eq!(
            max_summary_context(Some(TIER_LARGE_MIN_BYTES), false),
            32_768
        );
        assert_eq!(max_summary_context(None, true), 32_768);
    }

    /// Unknown memory favors small models to avoid crashes.
    #[test]
    fn unknown_memory_falls_to_the_small_tier() {
        assert_eq!(tier_for_memory(None), SummaryTier::Small);
        assert_eq!(tier_for_memory(Some(0)), SummaryTier::Small);
    }

    /// Require deliberate test updates when changing models shipped by tier.
    #[test]
    fn each_tier_resolves_to_the_intended_model() {
        assert_eq!(
            model_for_tier(SummaryTier::Small).file,
            "Qwen3.5-4B-Q4_K_M.gguf",
            "小の段は 4B を配る（ADR-0044）"
        );
        for tier in [SummaryTier::Medium, SummaryTier::Large] {
            assert_eq!(
                model_for_tier(tier).file,
                "Qwen3.5-9B-Q4_K_M.gguf",
                "{tier:?} の段は 9B を配る"
            );
        }
    }

    /// More RAM must never downgrade selection when a tier lacks a candidate.
    #[test]
    fn a_bigger_tier_never_gets_a_worse_model() {
        let tiers = [SummaryTier::Small, SummaryTier::Medium, SummaryTier::Large];
        for pair in tiers.windows(2) {
            let (lo, hi) = (model_for_tier(pair[0]), model_for_tier(pair[1]));
            assert!(
                hi.size_bytes >= lo.size_bytes,
                "{:?}({}) が {:?}({}) より小さいモデルを配っている",
                pair[1],
                hi.file,
                pair[0],
                lo.file
            );
        }
    }

    /// Two defaults in one tier would make selection ambiguous.
    #[test]
    fn at_most_one_tier_default_per_tier() {
        for tier in [SummaryTier::Small, SummaryTier::Medium, SummaryTier::Large] {
            let n = SUMMARY_MODELS
                .iter()
                .filter(|m| m.tier_default && m.tier == tier)
                .count();
            assert!(n <= 1, "{tier:?} の段に自動選択用が {n} 件ある");
        }
    }

    /// Avoid --no-think on Qwen2.5-7B because it changes wording.
    #[test]
    fn qwen25_does_not_get_no_think() {
        assert!(!needs_no_think(QWEN25_7B_SUMMARY_MODEL));
    }

    /// Always suppress English reasoning for Qwen3 (verified 2026-08-30).
    #[test]
    fn qwen3_family_models_get_no_think() {
        let q3: Vec<_> = SUMMARY_MODELS
            .iter()
            .filter(|m| m.file.starts_with("Qwen3"))
            .collect();
        assert!(!q3.is_empty(), "Qwen3 系がカタログに 1 件も無い");
        for m in q3 {
            assert!(m.thinking, "{}: Qwen3 系なのに thinking=false", m.file);
            assert!(needs_no_think(m.file), "{}: --no-think が渡らない", m.file);
        }
    }

    /// Keep manually installed models' prompts unchanged.
    #[test]
    fn unknown_models_keep_the_previous_behaviour() {
        assert!(summary_model("not-in-catalog.gguf").is_none());
        assert!(!needs_no_think("not-in-catalog.gguf"));
    }

    fn models_dir_with(files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mojiroku-tier-{}-{:?}",
            files.len(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for f in files {
            fs::write(dir.join(f), b"x").unwrap();
        }
        dir
    }

    /// Preserve existing downloads even when tier recommendations differ (Issue #30).
    ///
    /// With one cached model the smallest-file fallback masks removal of the cache-first branch,
    /// confirmed by mutation. See multiple_cached_models_resolve_deterministically for branch
    /// coverage.
    #[test]
    fn cached_model_wins_over_the_tier_choice() {
        let candidate = SUMMARY_MODELS
            .iter()
            .find(|m| !m.tier_default)
            .expect("自動選択されないモデルが 1 件も無い");
        let dir = models_dir_with(&[candidate.file]);

        // Avoid downloads regardless of installed memory.
        for mem in [None, Some(8 * GIB), Some(16 * GIB), Some(64 * GIB)] {
            assert_eq!(
                select_summary_model(mem, &dir).file,
                candidate.file,
                "メモリ {mem:?}: 手元のモデルを無視して別のものを選んだ"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Offline selection uses another cached model if the preference is unavailable.
    #[test]
    fn cached_summary_model_never_picks_a_missing_file() {
        let empty = models_dir_with(&[]);
        assert!(cached_summary_model(None, Some(16 * GIB), &empty).is_none());
        let _ = fs::remove_dir_all(&empty);

        let on_disk = SUMMARY_MODELS
            .iter()
            .find(|m| m.adopted)
            .expect("採用モデルが無い");
        let other = SUMMARY_MODELS
            .iter()
            .find(|m| m.adopted && m.file != on_disk.file)
            .expect("採用モデルが 2 件未満");
        let dir = models_dir_with(&[on_disk.file]);
        for mem in [None, Some(8 * GIB), Some(64 * GIB)] {
            assert_eq!(
                cached_summary_model(None, mem, &dir).map(|m| m.file),
                Some(on_disk.file)
            );
            assert_eq!(
                cached_summary_model(Some(other.file), mem, &dir).map(|m| m.file),
                Some(on_disk.file),
                "未取得の選択を返した"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_part_of_a_summary_model_is_not_a_downloaded_one() {
        let dir = std::env::temp_dir().join(format!("mojiroku-whole-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let model = SummaryModel {
            file: "small.gguf",
            base_url: "",
            sha256: "",
            size_bytes: 3,
            tier: SUMMARY_MODELS[0].tier,
            license: "",
            thinking: false,
            adopted: true,
            tier_default: false,
        };
        assert!(!summary_model_downloaded(&model, &dir));
        for (text, whole) in [("ab", false), ("abc", true), ("abcd", false)] {
            fs::write(dir.join(model.file), text).unwrap();
            assert_eq!(summary_model_downloaded(&model, &dir), whole, "{text}");
        }
        fs::remove_dir_all(&dir).ok();
    }

    /// Fresh installs use the tier recommendation.
    #[test]
    fn empty_models_dir_falls_back_to_the_tier_choice() {
        let dir = models_dir_with(&[]);
        let cases = [
            // Low or unknown memory keeps the default.
            (None, DEFAULT_SUMMARY_MODEL),
            (Some(8 * GIB), DEFAULT_SUMMARY_MODEL),
            // 16 GB and above gets 9B.
            (Some(16 * GIB), "Qwen3.5-9B-Q4_K_M.gguf"),
            (Some(64 * GIB), "Qwen3.5-9B-Q4_K_M.gguf"),
        ];
        for (mem, want) in cases {
            assert_eq!(select_summary_model(mem, &dir).file, want, "メモリ {mem:?}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Keep cached 7B even when tiers recommend 4B or 9B (Issue #30, ADR-0044).
    #[test]
    fn an_existing_install_is_not_upgraded_behind_the_users_back() {
        let dir = models_dir_with(&[QWEN25_7B_SUMMARY_MODEL]);
        for mem in [
            None,
            Some(8 * GIB),
            Some(16 * GIB),
            Some(64 * GIB),
            Some(128 * GIB),
        ] {
            assert_eq!(
                select_summary_model(mem, &dir).file,
                QWEN25_7B_SUMMARY_MODEL,
                "メモリ {mem:?}: 手元の 7B を無視して別のモデルを落としにいった"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Choose the smallest available model deterministically.
    #[test]
    fn multiple_cached_models_resolve_deterministically() {
        let files: Vec<&str> = SUMMARY_MODELS.iter().map(|m| m.file).collect();
        let dir = models_dir_with(&files);
        // Cached default matches the tier choice.
        assert_eq!(select_summary_model(None, &dir).file, DEFAULT_SUMMARY_MODEL);

        // Removing it selects the smallest remaining file.
        fs::remove_file(dir.join(DEFAULT_SUMMARY_MODEL)).unwrap();
        let smallest = SUMMARY_MODELS
            .iter()
            .filter(|m| m.file != DEFAULT_SUMMARY_MODEL)
            .min_by_key(|m| m.size_bytes)
            .unwrap();
        assert_eq!(select_summary_model(None, &dir).file, smallest.file);
        let _ = fs::remove_dir_all(&dir);
    }

    /// An adopted model other than the default (currently 7B): the representative switch target.
    fn an_adopted_non_default() -> &'static SummaryModel {
        SUMMARY_MODELS
            .iter()
            .find(|m| m.adopted && m.file != DEFAULT_SUMMARY_MODEL)
            .expect("the default is the only adopted model")
    }

    /// **An explicit switch beats the cache.** With 7B on disk and 9B chosen in Settings,
    /// 9B is returned (so the next summary downloads it). Without this the Settings picker
    /// would do nothing. Mutation check: removing the explicit branch returns the cached 7B.
    #[test]
    fn explicit_choice_beats_the_cached_model() {
        let dir = models_dir_with(&[DEFAULT_SUMMARY_MODEL]);
        let target = an_adopted_non_default();
        for mem in [None, Some(8 * GIB), Some(16 * GIB), Some(64 * GIB)] {
            assert_eq!(
                select_summary_model_with(Some(target.file), mem, &dir).file,
                target.file,
                "memory {mem:?}: ignored the model chosen in Settings"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Unadopted, unknown, or empty requests give the same answer as auto. A hand-edited
    /// settings.json cannot ship a model that has not passed the quality gate, and a stale
    /// model name does not break anything. Mutation check: dropping the `adopted` filter
    /// returns the unadopted candidate.
    #[test]
    fn unadopted_or_unknown_choice_falls_back_to_auto() {
        let dir = models_dir_with(&[]);
        // Every catalog model is adopted since ADR-0044; the unadopted case is checked
        // whenever a candidate is added back.
        let candidates: Vec<Option<&str>> = SUMMARY_MODELS
            .iter()
            .filter(|m| !m.adopted)
            .map(|m| Some(m.file))
            .collect();
        for mem in [None, Some(16 * GIB), Some(64 * GIB)] {
            let auto = select_summary_model(mem, &dir).file;
            for requested in
                candidates
                    .iter()
                    .copied()
                    .chain([Some("no-such-model.gguf"), Some(""), None])
            {
                assert_eq!(
                    select_summary_model_with(requested, mem, &dir).file,
                    auto,
                    "memory {mem:?} / requested {requested:?}: diverged from auto"
                );
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "network: 約7MB tar.bz2 DL + 展開"]
    fn download_and_extract_diar_seg_model() {
        let dir = std::env::temp_dir().join("mojiroku-diarseg-test");
        let _ = fs::remove_file(dir.join(DEFAULT_DIAR_SEG_MODEL));
        let path = ensure_diar_seg_model(&dir, None).unwrap();
        assert!(path.exists());
        let len = fs::metadata(&path).unwrap().len();
        // Expect the ~6 MB f32 model, not the 1.5 MB int8 variant.
        assert!(len > 5_000_000, "expected f32 model.onnx ~6.0MB, got {len}");
        // No temporary archive remains.
        assert!(!dir
            .join("sherpa-pyannote-segmentation-3-0.tar.bz2.part")
            .exists());
    }

    #[test]
    #[ignore = "network + 547MB download"]
    fn download_default_model() {
        let dir = std::env::temp_dir().join("mojiroku-models-test");
        let path = ensure_model(
            DEFAULT_WHISPER_MODEL,
            &whisper_model_url(DEFAULT_WHISPER_MODEL),
            &dir,
            None,
        )
        .unwrap();
        assert!(path.exists());
        assert!(fs::metadata(&path).unwrap().len() > 100_000_000);
    }

    #[test]
    fn full_whisper_requires_an_explicit_catalog_choice() {
        for requested in [
            None,
            Some(""),
            Some("unknown.bin"),
            Some("../ggml-large-v3-q5_0.bin"),
        ] {
            assert_eq!(select_whisper_model(requested).file, DEFAULT_WHISPER_MODEL);
        }
        assert_eq!(
            select_whisper_model(Some(FULL_WHISPER_MODEL)).file,
            FULL_WHISPER_MODEL
        );
        assert_eq!(
            select_whisper_model(Some(DEFAULT_WHISPER_MODEL)).file,
            DEFAULT_WHISPER_MODEL
        );
        for model in WHISPER_MODELS {
            assert_eq!(expected_sha256(model.file), Some(model.sha256));
            assert_eq!(model.sha256.len(), 64);
            let revision = match model.engine {
                TranscriptionEngine::Whisper => "5359861c739e955e79d9a303bcbc70fb988958b1",
                TranscriptionEngine::Cohere => "c5ee570b152bafdede71a08da15a10526d889209",
            };
            let url = whisper_model_url(model.file);
            assert!(url.contains(revision) && url.ends_with(model.file), "{url}");
        }
    }

    #[test]
    #[ignore = "downloads the 575 MB live models; run explicitly for the fresh-cache regression"]
    fn prepares_live_models_with_only_full_model_cached() {
        let dir = std::env::temp_dir().join(format!(
            "mojiroku-live-download-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let full = dir.join(FULL_WHISPER_MODEL);
        let original = b"offline model is unrelated to live-model preparation";
        fs::write(&full, original).unwrap();
        assert!(!live_transcription_models_ready(&dir));
        ensure_live_transcription_models(&dir, None).unwrap();
        assert!(live_transcription_models_ready(&dir));
        assert_eq!(fs::read(&full).unwrap(), original);
        // A second preparation reuses the downloaded model, without rewriting it.
        let turbo = dir.join(DEFAULT_WHISPER_MODEL);
        let modified = fs::metadata(&turbo).unwrap().modified().unwrap();
        ensure_live_transcription_models(&dir, None).unwrap();
        assert_eq!(fs::metadata(&turbo).unwrap().modified().unwrap(), modified);
        fs::remove_dir_all(dir).unwrap();
    }
}
