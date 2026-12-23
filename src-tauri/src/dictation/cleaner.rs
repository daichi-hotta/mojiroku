//! The local summary model as a text cleaner: `mojiroku-llm --polish` (ADR-0065).

use std::path::{Path, PathBuf};
use std::time::Duration;

use mojiroku_core::lang::Lang;
use tauri::{AppHandle, Manager};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::sync::{oneshot, watch};

/// Loading a model that is not in the file cache can take longer. The transcript is then pasted
/// as it is, because the user is waiting for the text.
const TIMEOUT: Duration = Duration::from_secs(10);
/// The model needs more time to write a longer text.
const TIMEOUT_PER_CHAR: Duration = Duration::from_millis(50);
/// How long the model may take to load and to read its instructions while no text waits for it.
const READY_TIMEOUT: Duration = Duration::from_secs(60);
/// The sidecar writes this to stderr once it has read its instructions and saved the result.
const READY: &[u8] = b"polish: ready";
/// A killed process is gone in a moment. This only bounds the wait if its end is never reported.
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);

/// A running sidecar that loads its model at once and waits for the text. Ends on drop, and
/// only returns from it when the process is gone.
pub(super) struct Cleaner {
    /// The lines on its stdout. Closed when the process is gone.
    answers: UnboundedReceiver<Vec<u8>>,
    ready: watch::Receiver<bool>,
    child: Option<CommandChild>,
    /// Holds what the model made of its instructions, and nothing of a dictated text.
    state_dir: Option<PathBuf>,
}

impl Cleaner {
    pub(super) fn start(app: &AppHandle, model: &Path, lang: Lang) -> Option<Self> {
        let mut args = vec![
            "--polish".to_string(),
            model.to_string_lossy().into_owned(),
            lang.code().to_string(),
        ];
        let state_dir = app
            .path()
            .app_cache_dir()
            .ok()
            .map(|dir| dir.join("dictation"));
        if let Some(dir) = &state_dir {
            args.push(dir.to_string_lossy().into_owned());
        }
        let file = model.file_name().unwrap_or_default().to_string_lossy();
        if mojiroku_core::models::needs_no_think(&file) {
            args.push("--no-think".into());
        }
        let command = app.shell().sidecar("mojiroku-llm").ok()?.args(args);
        let (mut events, child) = command.spawn().ok()?;
        let (answer, answers) = unbounded_channel();
        let (is_ready, ready) = watch::channel(false);
        // Read the events from the start. The plugin holds only one, so the model's log would
        // stop the load while the user speaks.
        tauri::async_runtime::spawn(async move {
            while let Some(event) = events.recv().await {
                match event {
                    CommandEvent::Stdout(line) => {
                        let _ = answer.send(line);
                    }
                    CommandEvent::Stderr(line) if line.starts_with(READY) => {
                        let _ = is_ready.send(true);
                    }
                    _ => {}
                }
            }
        });
        Some(Self {
            answers,
            ready,
            child: Some(child),
            state_dir,
        })
    }

    /// Waits until the model has read its instructions and saved the result, which makes the next
    /// start faster. Returns at once if it has, and also when the process ends or when the other end
    /// of `stop` is gone.
    pub(super) fn wait_until_ready(&mut self, stop: oneshot::Receiver<()>) {
        tauri::async_runtime::block_on(async {
            tokio::select! {
                _ = tokio::time::timeout(READY_TIMEOUT, self.ready.wait_for(|ready| *ready)) => {}
                _ = stop => {}
            }
        });
    }

    /// The model's version of `text`, or `None` if it failed or took too long.
    pub(super) fn clean(&mut self, text: &str) -> Option<String> {
        let line = format!("{}\n", serde_json::to_string(text).ok()?);
        // This fails if the process has ended. The closed `answers` say so too.
        let _ = self.child.as_mut()?.write(line.as_bytes());
        let limit = TIMEOUT + TIMEOUT_PER_CHAR * text.chars().count() as u32;
        let next = tauri::async_runtime::block_on(async {
            tokio::time::timeout(limit, self.answers.recv()).await
        });
        match next {
            Ok(Some(line)) => answer(&line),
            // It ended by itself. A damaged state must not stop the cleaner every time.
            Ok(None) => {
                if let Some(dir) = &self.state_dir {
                    let _ = std::fs::remove_dir_all(dir);
                }
                None
            }
            Err(_) => None,
        }
    }
}

impl Drop for Cleaner {
    /// Waits for the end of the process: the caller releases the permit for heavy work next, and
    /// the model must have left the memory by then (ADR-0021).
    fn drop(&mut self) {
        let Some(child) = self.child.take() else {
            return;
        };
        let _ = child.kill();
        let _ = tauri::async_runtime::block_on(async {
            tokio::time::timeout(EXIT_TIMEOUT, async {
                while self.answers.recv().await.is_some() {}
            })
            .await
        });
    }
}

/// The text in `{"index":0,"text":"…"}`; an answer with `error` has none.
fn answer(line: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(line).ok()?;
    value.get("text")?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::answer;

    #[test]
    fn only_an_answer_with_text_counts() {
        assert_eq!(
            answer(b"{\"index\":0,\"text\":\"\xe3\x81\xaf\xe3\x81\x84\xe3\x80\x82\"}\n").as_deref(),
            Some("はい。")
        );
        assert_eq!(
            answer(br#"{"index":0,"error":"the text is too long"}"#),
            None
        );
        assert_eq!(answer(b"not json"), None);
    }
}
