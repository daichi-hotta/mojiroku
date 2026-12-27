//! Translates the captions of a running recording (ADR-0037, ADR-0080). Recording never waits for
//! this module.
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_shell::{process::CommandChild, ShellExt};
use tokio_util::sync::CancellationToken;

use crate::live_translator::{Translator, FAILED};

/// Captions of one turn. The live captions wait until it ends.
pub(crate) const MAX_CAPTIONS: usize = 6;
/// Without captions for this long, the model leaves the memory.
const IDLE: Duration = Duration::from_secs(60);
/// The user reads about other work only when it takes longer than a turn of the live captions.
const NORMAL_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TargetLanguage {
    Ja,
    En,
}

impl TargetLanguage {
    fn code(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
        }
    }
}

/// A caption without a translation.
#[derive(Clone, Deserialize)]
pub(crate) struct Caption {
    id: u64,
    text: String,
}

impl Caption {
    fn translated(&self, text: Option<String>) -> TranslatedCaption {
        TranslatedCaption {
            id: self.id,
            source_text: self.text.clone(),
            text,
        }
    }
}

struct Activity {
    epoch: u64,
    session_id: String,
    target: TargetLanguage,
    cancel: CancellationToken,
    /// What the screen waits for, the most urgent first.
    waiting: Vec<Caption>,
}

#[derive(Default)]
struct Control {
    epoch: u64,
    active: Option<Activity>,
}

impl Control {
    fn begin(&mut self, session_id: String, target: TargetLanguage) -> u64 {
        if let Some(old) = self.active.take() {
            old.cancel.cancel();
        }
        self.epoch += 1;
        self.active = Some(Activity {
            epoch: self.epoch,
            session_id,
            target,
            cancel: CancellationToken::new(),
            waiting: Vec::new(),
        });
        self.epoch
    }

    /// `waiting` replaces the captions from before.
    fn want(
        &mut self,
        epoch: u64,
        session: &str,
        waiting: Vec<Caption>,
    ) -> Result<(TargetLanguage, CancellationToken), String> {
        let active = self
            .active
            .as_mut()
            .filter(|a| a.epoch == epoch && a.session_id == session)
            .ok_or("translation.cancelled")?;
        active.waiting = waiting;
        Ok((active.target, active.cancel.clone()))
    }

    /// The captions of the next turn.
    fn next(&self, epoch: u64) -> Vec<Caption> {
        let active = self.active.as_ref().filter(|a| a.epoch == epoch);
        let waiting = active.map_or(&[][..], |a| &a.waiting);
        waiting.iter().take(MAX_CAPTIONS).cloned().collect()
    }

    fn end(&mut self, epoch: u64) {
        if self.active.as_ref().is_some_and(|a| a.epoch == epoch) {
            if let Some(active) = self.active.take() {
                active.cancel.cancel();
            }
        }
    }

    fn end_session(&mut self, session: &str) {
        if let Some(epoch) = self
            .active
            .as_ref()
            .filter(|a| a.session_id == session)
            .map(|a| a.epoch)
        {
            self.end(epoch);
        }
    }
}

#[derive(Clone, PartialEq)]
struct ModelStamp {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

fn model_stamp(path: &Path) -> Option<ModelStamp> {
    let metadata = std::fs::metadata(path).ok()?;
    Some(ModelStamp {
        path: path.to_owned(),
        size: metadata.len(),
        modified: metadata.modified().ok()?,
    })
}

#[derive(Default)]
pub(crate) struct LiveTranslationState {
    control: Mutex<Control>,
    work: tokio::sync::Mutex<()>,
    /// The loaded model and the epoch it was loaded for. A turn holds the permit for heavy work
    /// before it locks this.
    translator: tokio::sync::Mutex<Option<(u64, Translator)>>,
    verified_model: Mutex<Option<ModelStamp>>,
}

pub(crate) fn cancel_session(app: &AppHandle, session: &str) {
    if let Some(state) = app.try_state::<LiveTranslationState>() {
        state.control.lock().unwrap().end_session(session);
    }
}

/// Ends the sidecar with the translation model, if there is one. All other heavy work calls this once
/// it has the permit: two models of 6 GB do not fit into 16 GB.
pub(crate) async fn unload(app: &AppHandle) {
    if let Some(state) = app.try_state::<LiveTranslationState>() {
        state.unload_if(|_, _| true).await;
    }
}

impl LiveTranslationState {
    /// One turn of the translator of `epoch`, or of a new one from `start`. The caller has the permit
    /// for heavy work.
    pub(crate) async fn turn(
        &self,
        epoch: u64,
        start: impl Fn() -> Result<Translator, String>,
        captions: &[&str],
        cancel: &CancellationToken,
        mut on_answer: impl FnMut(usize, Option<String>),
    ) -> Result<(), String> {
        let mut loaded = self.translator.lock().await;
        if let Some((of, mut translator)) = loaded.take() {
            if of == epoch {
                let result = translator.turn(captions, cancel, &mut on_answer).await;
                if result.is_ok() {
                    *loaded = Some((epoch, translator));
                    return result;
                }
                translator.end().await;
                // The system can have ended it since the last turn, so a new one tries again.
                if result != Err(FAILED.into()) {
                    return result;
                }
            } else {
                translator.end().await;
            }
        }
        let mut translator = start()?;
        let result = translator.turn(captions, cancel, on_answer).await;
        if result.is_ok() {
            *loaded = Some((epoch, translator));
        } else {
            // The permit may be released only once the memory is free.
            translator.end().await;
        }
        result
    }

    /// Whether no translator is left afterwards that `which` was asked about.
    pub(crate) async fn unload_if(&self, which: impl Fn(u64, &Translator) -> bool) -> bool {
        let mut loaded = self.translator.lock().await;
        match loaded.take() {
            Some((epoch, translator)) if which(epoch, &translator) => translator.end().await,
            other => *loaded = other,
        }
        loaded.is_none()
    }
}

/// Ends the translator of `epoch` when its translation ends or no captions come any more.
fn unload_later(app: &AppHandle, epoch: u64, cancel: CancellationToken) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let ended = tokio::time::timeout(IDLE / 4, cancel.cancelled()).await;
            let state = app.state::<LiveTranslationState>();
            let unneeded = |of: u64, translator: &Translator| {
                of == epoch && (ended.is_ok() || translator.idle_for() >= IDLE)
            };
            if state.unload_if(unneeded).await || ended.is_ok() {
                return;
            }
        }
    });
}

#[derive(Serialize)]
pub(crate) struct TranslationActivity {
    epoch: u64,
    session_id: String,
    model_bytes: u64,
}

#[derive(Clone, Serialize)]
pub(crate) struct TranslatedCaption {
    id: u64,
    source_text: String,
    /// `None` when this caption failed. The others of its turn still count.
    text: Option<String>,
}

#[derive(Clone, Serialize)]
struct Progress {
    stage: &'static str,
    done: u64,
    total: Option<u64>,
}

fn progress(app: &AppHandle, event: &str, stage: &'static str, done: u64, total: Option<u64>) {
    let _ = app.emit(event, Progress { stage, done, total });
}

fn translation_memory_supported(bytes: Option<u64>) -> bool {
    bytes.is_some_and(|bytes| bytes >= 16 * 1024 * 1024 * 1024)
}

/// Whether this Mac has the memory live translation needs. The meeting panel asks before it
/// offers the model download, so an 8 GB Mac is not offered a 5.7 GB model it cannot use.
#[tauri::command]
pub(crate) fn live_translation_supported() -> bool {
    translation_memory_supported(mojiroku_core::hardware::total_memory_bytes())
}

#[tauri::command]
pub(crate) fn begin_live_translation(
    app: AppHandle,
    state: State<'_, LiveTranslationState>,
    target: TargetLanguage,
) -> Result<TranslationActivity, String> {
    if !translation_memory_supported(mojiroku_core::hardware::total_memory_bytes()) {
        return Err("translation.requires_16gb".into());
    }
    let session = crate::live_stt::session_id(&app.state::<crate::live_stt::LiveSttState>())
        .ok_or("translation.no_session")?;
    let epoch = state.control.lock().unwrap().begin(session.clone(), target);
    Ok(TranslationActivity {
        epoch,
        session_id: session,
        model_bytes: mojiroku_core::models::TRANSLATION_MODEL_BYTES,
    })
}

#[tauri::command]
pub(crate) fn end_live_translation(state: State<'_, LiveTranslationState>, epoch: u64) {
    state.control.lock().unwrap().end(epoch);
}

/// A sidecar prompt in a fresh temp file (`create_new`, 0600), removed on drop.
/// Shared with the local summary path (`commands::transcription::run_local_llm`).
pub(crate) struct PromptFile(pub(crate) PathBuf);

impl PromptFile {
    pub(crate) fn create(text: &str) -> Result<Self, String> {
        use std::io::Write;
        let path =
            std::env::temp_dir().join(format!("mojiroku-prompt-{}.txt", uuid::Uuid::new_v4()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path).map_err(|_| "translation.input_file")?;
        let owned = Self(path);
        file.write_all(text.as_bytes())
            .map_err(|_| "translation.input_file")?;
        Ok(owned)
    }
}

impl Drop for PromptFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Kills the child on drop unless it has already terminated (set the inner value to `None` then).
pub(crate) struct ChildGuard(pub(crate) Option<CommandChild>);
impl ChildGuard {
    pub(crate) fn kill(&mut self) {
        if let Some(child) = self.0.take() {
            let _ = child.kill();
        }
    }
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill();
    }
}

fn live_session(app: &AppHandle) -> Result<String, String> {
    crate::live_stt::session_id(&app.state::<crate::live_stt::LiveSttState>())
        .ok_or_else(|| "translation.cancelled".into())
}

/// The captions that wait now, while `translate_live_captions` waits for its turn.
#[tauri::command]
pub(crate) fn set_waiting_live_captions(
    app: AppHandle,
    state: State<'_, LiveTranslationState>,
    epoch: u64,
    captions: Vec<Caption>,
) -> Result<(), String> {
    let session = live_session(&app)?;
    let mut control = state.control.lock().unwrap();
    control.want(epoch, &session, captions).map(drop)
}

/// Waits for a turn and translates the most urgent of the captions that wait then. An event brings
/// each translation as soon as it is done, so none is lost when the recording stops during the turn.
/// The result has them again, because it can overtake the events, and only it has those that failed.
#[tauri::command]
pub(crate) async fn translate_live_captions(
    app: AppHandle,
    state: State<'_, LiveTranslationState>,
    epoch: u64,
    captions: Vec<Caption>,
) -> Result<Vec<TranslatedCaption>, String> {
    let session = live_session(&app)?;
    let (target, cancel) = state
        .control
        .lock()
        .unwrap()
        .want(epoch, &session, captions)?;
    let _work = unless_cancelled(&cancel, state.work.lock()).await?;
    let event = format!("translation://progress/{epoch}");
    let model = ready_model(&app, &state, &event, &cancel).await?;
    let permit = unless_cancelled(&cancel, heavy_permit(&app, &event)).await?;
    // What was said during the wait belongs to this turn.
    let captions = state.control.lock().unwrap().next(epoch);
    if captions.is_empty() {
        return Ok(Vec::new());
    }
    progress(&app, &event, "translate", 0, None);
    let texts: Vec<&str> = captions.iter().map(|c| c.text.as_str()).collect();
    let mut translated: Vec<_> = captions.iter().map(|c| c.translated(None)).collect();
    let on_answer = |index: usize, text| {
        translated[index] = captions[index].translated(text);
        if translated[index].text.is_some() {
            let event = format!("translation://caption/{epoch}");
            let _ = app.emit(&event, &translated[index]);
        }
    };
    let start = || {
        let sidecar = app.shell().sidecar("mojiroku-llm");
        let sidecar = sidecar.map_err(|_| "translation.start_failed")?;
        let arguments = Translator::arguments(&model, target.code());
        let translator = Translator::start(sidecar.args(arguments))?;
        unload_later(&app, epoch, cancel.clone());
        Ok(translator)
    };
    let result = state.turn(epoch, start, &texts, &cancel, on_answer).await;
    drop(permit);
    if result
        .as_ref()
        .is_err_and(|error| error != "translation.cancelled")
    {
        *state.verified_model.lock().unwrap() = None;
    }
    result.map(|()| translated)
}

async fn unless_cancelled<T>(
    cancel: &CancellationToken,
    wait: impl std::future::Future<Output = T>,
) -> Result<T, String> {
    tokio::select! {
        _ = cancel.cancelled() => Err("translation.cancelled".into()),
        done = wait => Ok(done),
    }
}

/// The verified model file, downloaded if it is missing.
async fn ready_model(
    app: &AppHandle,
    state: &LiveTranslationState,
    event: &str,
    cancel: &CancellationToken,
) -> Result<PathBuf, String> {
    let models = crate::commands::resolve_models_dir(app)?;
    let path = models.join(mojiroku_core::models::TRANSLATION_MODEL_FILE);
    let stamp = model_stamp(&path);
    if stamp.is_some() && *state.verified_model.lock().unwrap() == stamp {
        return Ok(path);
    }
    let path = crate::model_downloads::ensure_download(
        app,
        mojiroku_core::models::TRANSLATION_MODEL_FILE,
        cancel,
        |done, total| progress(app, event, "download", done, total),
    )
    .await?;
    *state.verified_model.lock().unwrap() = model_stamp(&path);
    Ok(path)
}

async fn heavy_permit(app: &AppHandle, event: &str) -> tokio::sync::SemaphorePermit<'static> {
    let permit = crate::commands::acquire_heavy_job_permit();
    tokio::pin!(permit);
    if let Ok(permit) = tokio::time::timeout(NORMAL_WAIT, &mut permit).await {
        return permit;
    }
    progress(app, event, "queued", 0, None);
    permit.await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[test]
    fn translation_rejects_low_or_unknown_memory_before_model_work() {
        for bytes in [
            None,
            Some(0),
            Some(8 * 1024 * 1024 * 1024),
            Some(16 * 1024 * 1024 * 1024 - 1),
        ] {
            assert!(!translation_memory_supported(bytes));
        }
        assert!(translation_memory_supported(Some(16 * 1024 * 1024 * 1024)));
    }

    fn captions(ids: std::ops::Range<u64>) -> Vec<Caption> {
        let caption = |id| Caption {
            id,
            text: format!("caption {id}"),
        };
        ids.map(caption).collect()
    }

    #[test]
    fn a_turn_takes_the_first_of_the_captions_that_wait_when_it_begins() {
        let mut state = Control::default();
        let epoch = state.begin("one".into(), TargetLanguage::Ja);
        assert!(state.next(epoch).is_empty());
        state.want(epoch, "one", captions(0..2)).unwrap();
        state.want(epoch, "one", captions(5..20)).unwrap();
        let ids: Vec<_> = state.next(epoch).iter().map(|c| c.id).collect();
        assert_eq!(ids, [5, 6, 7, 8, 9, 10]);
    }

    #[test]
    fn an_old_stop_or_request_does_not_reach_a_new_target_or_session() {
        let mut state = Control::default();
        let first = state.begin("one".into(), TargetLanguage::Ja);
        let (_, token) = state.want(first, "one", captions(0..1)).unwrap();
        let second = state.begin("two".into(), TargetLanguage::En);
        assert!(token.is_cancelled());
        state.end(first);
        state.end_session("one");
        assert!(state.want(first, "one", captions(0..1)).is_err());
        assert!(state.next(first).is_empty());
        let (_, token) = state.want(second, "two", captions(0..1)).unwrap();
        assert!(!token.is_cancelled());
        state.end_session("two");
        assert!(token.is_cancelled());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn only_the_translator_that_is_not_needed_ends() {
        let state = LiveTranslationState::default();
        assert!(state.unload_if(|_, _| true).await);
        let translator = crate::live_translator::test_translator("exec sleep 30");
        *state.translator.lock().await = Some((2, translator));
        assert!(!state.unload_if(|epoch, _| epoch == 1).await);
        assert!(!state.unload_if(|_, t| t.idle_for() >= IDLE).await);
        let ended = state.unload_if(|epoch, _| epoch == 2);
        let ended = tokio::time::timeout(Duration::from_secs(3), ended).await;
        assert!(ended.unwrap());
        assert!(state.translator.lock().await.is_none());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_translator_that_ended_between_two_turns_is_started_again() {
        // Each answers one turn with its process ID and exits.
        let script = r#"read -r turn; echo "{\"index\":0,\"text\":\"$$\"}"; echo '{"done":true}'"#;
        let state = LiveTranslationState::default();
        let token = CancellationToken::new();
        let starts = std::cell::Cell::new(0);
        let start = |script: &str| {
            starts.set(starts.get() + 1);
            Ok(crate::live_translator::test_translator(script))
        };
        let mut answers = Vec::new();
        for _ in 0..2 {
            let keep = |_, text: Option<String>| answers.push(text.unwrap());
            let turn = state.turn(1, || start(script), &["a"], &token, keep);
            turn.await.unwrap();
        }
        assert_eq!(starts.get(), 2);
        assert_ne!(answers[0], answers[1]);

        // One that fails at once does not go on for ever.
        let turn = state.turn(1, || start("exit 1"), &["a"], &token, |_, _| {});
        assert_eq!(turn.await.unwrap_err(), FAILED);
        assert_eq!(starts.get(), 3);
        assert!(state.translator.lock().await.is_none());
    }

    #[test]
    fn prompt_files_are_private_and_removed() {
        let prompt = PromptFile::create("test caption").unwrap();
        let path = prompt.0.clone();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "test caption");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        drop(prompt);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn captions_get_their_turn_between_two_translations() {
        let stop = Arc::new(AtomicBool::new(false));
        let live = |stop: &Arc<AtomicBool>| {
            let stop = Arc::clone(stop);
            tokio::task::spawn_blocking(move || crate::commands::wait_for_live_job(&stop))
        };
        let first = crate::commands::acquire_heavy_job_permit().await;
        let captions = live(&stop);
        tokio::time::sleep(Duration::from_millis(100)).await;
        // The next translation asks while the captions already wait.
        let second = crate::commands::acquire_heavy_job_permit();
        tokio::pin!(second);
        let soon = Duration::from_millis(100);
        assert!(tokio::time::timeout(soon, &mut second).await.is_err());
        drop(first);
        let turn = captions.await.unwrap().expect("the turn of the captions");
        assert!(tokio::time::timeout(soon, &mut second).await.is_err());
        drop(turn);
        let second = second.await;

        // Stop ends the wait, also while a translation runs.
        let captions = live(&stop);
        stop.store(true, Ordering::Relaxed);
        assert!(captions.await.unwrap().is_none());
        drop(second);
    }
}
