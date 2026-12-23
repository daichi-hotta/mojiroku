//! The local summary model as a text cleaner: `mojiroku-llm --polish` (ADR-0065).

use std::path::Path;
use std::time::Duration;

use mojiroku_core::lang::Lang;
use tauri::async_runtime::Receiver;
use tauri::AppHandle;
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;

/// Includes loading a model that is not in the file cache. After that the transcript is
/// pasted as it is.
const TIMEOUT: Duration = Duration::from_secs(20);

/// A running sidecar that loads its model at once and waits for the text. Ends on drop, and
/// only returns from it when the process is gone.
pub(super) struct Cleaner {
    events: Receiver<CommandEvent>,
    child: Option<CommandChild>,
}

impl Cleaner {
    pub(super) fn start(app: &AppHandle, model: &Path, lang: Lang) -> Option<Self> {
        let mut args = vec![
            "--polish".to_string(),
            model.to_string_lossy().into_owned(),
            lang.code().to_string(),
        ];
        let file = model.file_name().unwrap_or_default().to_string_lossy();
        if mojiroku_core::models::needs_no_think(&file) {
            args.push("--no-think".into());
        }
        let command = app.shell().sidecar("mojiroku-llm").ok()?.args(args);
        let (events, child) = command.spawn().ok()?;
        Some(Self {
            events,
            child: Some(child),
        })
    }

    /// The model's version of `text`, or `None` if it failed or took too long.
    pub(super) fn clean(&mut self, text: &str) -> Option<String> {
        let line = format!("{}\n", serde_json::to_string(text).ok()?);
        self.child.as_mut()?.write(line.as_bytes()).ok()?;
        let events = &mut self.events;
        tauri::async_runtime::block_on(async {
            tokio::time::timeout(TIMEOUT, async {
                while let Some(event) = events.recv().await {
                    match event {
                        CommandEvent::Stdout(line) => return answer(&line),
                        CommandEvent::Terminated(_) | CommandEvent::Error(_) => return None,
                        _ => {}
                    }
                }
                None
            })
            .await
            .ok()
            .flatten()
        })
    }
}

impl Drop for Cleaner {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            let _ = child.kill();
        }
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
