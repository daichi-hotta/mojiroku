//! バックグラウンドジョブ投入コマンド（ADR-0024）。
//!
//! 既存録音を対象に「文字起こし」「後付け話者分離」を永続キューへ積み、即座に返す。
//! 実処理はワーカー（`crate::jobs`）が `HEAVY_ML_JOB` を 1 本ずつ取って回す。
//! **設定（言語・話者分離指定）は enqueue 時にスナップショット**して `JobParams` に固めるので、
//! キュー待機中に設定を変えても各ジョブは投入時点の指定で走る（ワーカーは live 設定を読まない）。

use super::*;
use crate::jobs::JobQueue;
use mojiroku_core::store::JobParams;
use tauri::State;

/// 現在のコンテンツ言語・STT 言語ヒントを `JobParams` へスナップショットする。
/// `super::insert_and_enqueue_transcribe`（録音停止・ファイル取り込みのフリップ）からも使う。
pub(crate) fn snapshot_params(app: &AppHandle, diarize: bool) -> Result<JobParams, String> {
    let cfg = load_settings(app)?;
    Ok(params_from_settings(&cfg, diarize))
}

fn params_from_settings(cfg: &crate::settings::Settings, diarize: bool) -> JobParams {
    JobParams {
        diarize,
        stt_lang: Some(cfg.effective_transcribe_language().to_string()),
        transcription_model: mojiroku_core::models::select_whisper_model(Some(
            &cfg.transcription_model,
        ))
        .file
        .to_string(),
        lang: cfg.effective_language().to_string(),
        auto_name: cfg.auto_name_speakers,
        terms: cfg.dictionary.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_language_survives_settings_changes_and_serialization() {
        let mut cfg = crate::settings::Settings {
            transcribe_language: "en".into(),
            ..Default::default()
        };
        let queued = params_from_settings(&cfg, false);
        cfg.transcribe_language = "ja".into();
        let restored: JobParams =
            serde_json::from_str(&serde_json::to_string(&queued).unwrap()).unwrap();
        assert_eq!(restored.stt_lang.as_deref(), Some("en"));
        assert_eq!(
            params_from_settings(&cfg, false).stt_lang.as_deref(),
            Some("ja")
        );
    }

    /// New jobs never carry Auto (`None`) or mixed mode (ADR-0051).
    #[test]
    fn new_jobs_always_carry_a_fixed_language() {
        for retired in ["", "auto", "mixed"] {
            let cfg = crate::settings::Settings {
                language: "en".into(),
                transcribe_language: retired.into(),
                ..Default::default()
            };
            assert_eq!(
                params_from_settings(&cfg, false).stt_lang.as_deref(),
                Some("en")
            );
        }
    }

    #[test]
    fn queued_model_is_independent_of_later_settings_changes() {
        use mojiroku_core::models::{DEFAULT_WHISPER_MODEL, FULL_WHISPER_MODEL};
        let mut cfg = crate::settings::Settings {
            transcription_model: FULL_WHISPER_MODEL.to_string(),
            ..Default::default()
        };
        let queued = params_from_settings(&cfg, true);
        cfg.transcription_model = DEFAULT_WHISPER_MODEL.to_string();
        assert_eq!(queued.transcription_model, FULL_WHISPER_MODEL);
        assert!(queued.diarize);
        assert_eq!(
            params_from_settings(&cfg, false).transcription_model,
            DEFAULT_WHISPER_MODEL
        );
        cfg.transcription_model = "unknown-model.bin".to_string();
        assert_eq!(
            params_from_settings(&cfg, false).transcription_model,
            DEFAULT_WHISPER_MODEL
        );
    }

    fn store_with_recording() -> SqliteStore {
        let store = SqliteStore::open_in_memory().unwrap();
        let rec = mojiroku_core::schemas::Recording {
            id: "r".into(),
            source_type: mojiroku_core::schemas::SourceType::File,
            title: None,
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-12-22T00:00:00Z".into(),
        };
        store.insert_recording_only(&rec).unwrap();
        store
    }

    fn start(
        store: &SqliteStore,
        target: &str,
        memory: bool,
        model: bool,
    ) -> Result<String, String> {
        let params = params_from_settings(&Default::default(), false);
        start_translation(store, "r", target, memory, model, params).map(|(id, _)| id)
    }

    #[test]
    fn translation_is_refused_without_memory_or_model() {
        let store = store_with_recording();
        assert_eq!(
            start(&store, "en", false, true).unwrap_err(),
            "error.translation.memory"
        );
        assert_eq!(
            start(&store, "en", true, false).unwrap_err(),
            "error.translation.model_missing"
        );
        assert!(start(&store, "fr", true, true).is_err());
        assert!(store.list_jobs(&["pending"]).unwrap().is_empty());
    }

    #[test]
    fn translation_job_carries_its_target_and_is_not_queued_twice() {
        let store = store_with_recording();
        let first = start(&store, "en", true, true).unwrap();
        let job = store.translation_job("r", "en").unwrap().unwrap();
        assert_eq!(job.id, first);
        assert_eq!(job.kind, mojiroku_core::store::TRANSLATE_JOB_KIND);
        assert_eq!(job.params.lang, "en");
        assert!(job.params.transcription_model.is_empty());
        assert_eq!(start(&store, "en", true, true).unwrap(), first);
        assert_ne!(start(&store, "ja", true, true).unwrap(), first);
        assert_eq!(store.list_jobs(&["pending"]).unwrap().len(), 2);
    }

    /// A queued job keeps the terms it was queued with (ADR-0024); older jobs have none.
    #[test]
    fn queued_terms_survive_settings_changes_and_old_jobs_have_none() {
        let mut cfg = crate::settings::Settings {
            dictionary: vec!["文字録".into(), "Tauri".into()],
            ..Default::default()
        };
        let queued = params_from_settings(&cfg, false);
        cfg.dictionary = vec!["whisper".into()];
        let restored: JobParams =
            serde_json::from_str(&serde_json::to_string(&queued).unwrap()).unwrap();
        assert_eq!(restored.terms, ["文字録", "Tauri"]);
        assert_eq!(params_from_settings(&cfg, false).terms, ["whisper"]);

        let old: JobParams = serde_json::from_str(
            r#"{"diarize":true,"stt_lang":"ja","transcription_model":"","auto_name":false,"lang":"ja"}"#,
        )
        .unwrap();
        assert!(old.terms.is_empty());
    }
}

/// 既存録音を（再）文字起こしするジョブを投入する。`diarize=true` なら STT に話者分離も含める。
/// 録音のみ保存（音声だけ先に確定）した行を後から文字起こしする経路でもある（ADR-0024）。
#[tauri::command]
pub(crate) fn transcribe_recording(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    queue: State<'_, JobQueue>,
    recording_id: String,
    diarize: bool,
) -> Result<StartJobResult, String> {
    let params = snapshot_params(&app, diarize)?;
    let job_id = uuid::Uuid::new_v4().to_string();
    store
        .enqueue_job(&job_id, &recording_id, "transcribe", &params)
        .map_err(|e| e.to_string())?;
    queue.wake();
    Ok(StartJobResult {
        recording_id,
        job_id: Some(job_id),
    })
}

/// 既存録音に**後から話者分離**を掛けるジョブを投入する（ベスト努力で表示名を引き継ぐ・ADR-0024）。
/// 文字起こし済みが前提（本文が無ければワーカーがエラーにする）。話者が既に付いていても
/// やり直せる（Issue #102）。会議（Live）は system（相手）トラックだけを分離し直し、自分（`self`）の
/// セグメントには触れない。
#[tauri::command]
pub(crate) fn diarize_recording(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    queue: State<'_, JobQueue>,
    recording_id: String,
) -> Result<StartJobResult, String> {
    // diarize ジョブに話者分離フラグは不要だが、params の形は共通なので false を入れる。
    let params = snapshot_params(&app, false)?;
    let job_id = uuid::Uuid::new_v4().to_string();
    store
        .enqueue_job(&job_id, &recording_id, "diarize", &params)
        .map_err(|e| e.to_string())?;
    queue.wake();
    Ok(StartJobResult {
        recording_id,
        job_id: Some(job_id),
    })
}

/// Decides `translate_recording` (ADR-0062). Returns the job id and whether it is new. A
/// translation of this recording into `target` that already waits or runs is reused.
fn start_translation(
    store: &SqliteStore,
    recording_id: &str,
    target: &str,
    memory_enough: bool,
    model_ready: bool,
    params: JobParams,
) -> Result<(String, bool), String> {
    if !matches!(target, "ja" | "en") {
        return Err(format!("Invalid translation target {target}"));
    }
    if !memory_enough {
        return Err("error.translation.memory".into());
    }
    if !model_ready {
        return Err("error.translation.model_missing".into());
    }
    if let Some(job) = store
        .translation_job(recording_id, target)
        .map_err(core_err)?
    {
        return Ok((job.id, false));
    }
    let job_id = uuid::Uuid::new_v4().to_string();
    // A translation never loads Whisper, so it holds no transcription model (ADR-0062).
    let params = JobParams {
        lang: target.to_string(),
        transcription_model: String::new(),
        ..params
    };
    store
        .enqueue_job(
            &job_id,
            recording_id,
            mojiroku_core::store::TRANSLATE_JOB_KIND,
            &params,
        )
        .map_err(core_err)?;
    Ok((job_id, true))
}

/// Queues the translation of a saved transcript into `target` ("ja" or "en"). Never downloads
/// the model: it must already be on disk.
#[tauri::command]
pub(crate) fn translate_recording(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    queue: State<'_, JobQueue>,
    recording_id: String,
    target: String,
) -> Result<StartJobResult, String> {
    let models_dir = resolve_models_dir(&app)?;
    let model_ready = crate::model_downloads::cached_snapshot(
        mojiroku_core::models::TRANSLATION_MODEL_FILE,
        &models_dir,
    )
    .status
        == "ready";
    let (job_id, new) = start_translation(
        &store,
        &recording_id,
        &target,
        crate::live_translation::live_translation_supported(),
        model_ready,
        snapshot_params(&app, false)?,
    )?;
    if new {
        queue.wake();
    }
    Ok(StartJobResult {
        recording_id,
        job_id: Some(job_id),
    })
}

#[derive(serde::Serialize)]
pub(crate) struct SegmentTranslations {
    translations: Vec<mojiroku_core::store::SegmentTranslation>,
    untranslated: usize,
    job: Option<mojiroku_core::store::Job>,
}

/// What is translated into `target` so far, how many lines remain, and the job doing it.
#[tauri::command]
pub(crate) fn get_segment_translations(
    store: State<'_, SqliteStore>,
    recording_id: String,
    target: String,
) -> Result<SegmentTranslations, String> {
    Ok(SegmentTranslations {
        translations: store
            .list_segment_translations(&recording_id, &target)
            .map_err(core_err)?,
        untranslated: store
            .untranslated_texts(&recording_id, &target)
            .map_err(core_err)?
            .len(),
        job: store
            .translation_job(&recording_id, &target)
            .map_err(core_err)?,
    })
}

/// 進行中・要注意なジョブ一覧（pending/running/failed、更新の新しい順）。
/// UI のキュー表示・履歴行の処理中/失敗バッジ用。完了（done/canceled）は含めない。
/// タイトル生成（Issue #4）と翻訳（ADR-0062）は裏方なので出さない。
#[tauri::command]
pub(crate) fn list_jobs(
    store: State<'_, SqliteStore>,
) -> Result<Vec<mojiroku_core::store::Job>, String> {
    let jobs = store
        .list_jobs(&["pending", "running", "failed"])
        .map_err(|e| e.to_string())?;
    Ok(jobs
        .into_iter()
        .filter(|j| !mojiroku_core::store::BACKGROUND_JOB_KINDS.contains(&j.kind.as_str()))
        .collect())
}

/// ジョブをキャンセルする。pending はその場で canceled、running は中断を求め、ワーカーが
/// 止まった時点で canceled として `job://update` を出す（Issue #114）。受け付けたら true。
#[tauri::command]
pub(crate) fn cancel_job(
    store: State<'_, SqliteStore>,
    queue: State<'_, crate::jobs::JobQueue>,
    job_id: String,
) -> Result<bool, String> {
    if store.cancel_job(&job_id).map_err(|e| e.to_string())? {
        return Ok(true);
    }
    if queue.request_cancel(&job_id) {
        return Ok(true);
    }
    // A translation that gave way between the two checks is `pending` again (Issue #383).
    store.cancel_job(&job_id).map_err(|e| e.to_string())
}
