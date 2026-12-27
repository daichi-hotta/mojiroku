//! The sidecar that keeps the translation model loaded while captions come (ADR-0080).
//! Nothing here logs or returns caption or translation text in an error.
use std::time::{Duration, Instant};

use tauri::async_runtime::Receiver;
use tauri_plugin_shell::process::{Command, CommandEvent};
use tokio_util::sync::CancellationToken;

use crate::line_translation::parse;
use crate::live_translation::ChildGuard;

/// Longest wait for the next answer, the loading of the model included.
const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// Longest line of the sidecar. A translation has at most 512 tokens.
const MAX_LINE_BYTES: usize = 64 * 1024;
const DONE: &[u8] = br#"{"done":true}"#;
pub(crate) const FAILED: &str = "translation.failed";

pub(crate) struct Translator {
    child: ChildGuard,
    events: Receiver<CommandEvent>,
    unread: Vec<u8>,
    last_used: Instant,
}

impl Translator {
    /// Starts the sidecar. It loads the model before it reads the first turn.
    pub(crate) fn start(command: Command) -> Result<Self, String> {
        let (events, child) = command
            .set_raw_out(true)
            .spawn()
            .map_err(|_| "translation.start_failed")?;
        Ok(Self {
            child: ChildGuard(Some(child)),
            events,
            unread: Vec::new(),
            last_used: Instant::now(),
        })
    }

    /// The arguments of `mojiroku-llm` for `start`.
    pub(crate) fn arguments(model: &std::path::Path, target: &str) -> [String; 4] {
        [
            "--translate-live".into(),
            model.to_string_lossy().into_owned(),
            target.into(),
            "--no-think".into(),
        ]
    }

    /// Translates the captions of one turn. `on_answer` gets the index of each and its translation as
    /// soon as it is done, `None` when it failed. After an error the translator is of no use any more:
    /// `end` it.
    pub(crate) async fn turn(
        &mut self,
        captions: &[&str],
        cancel: &CancellationToken,
        on_answer: impl FnMut(usize, Option<String>),
    ) -> Result<(), String> {
        self.turn_within(LONGEST_WAIT, captions, cancel, on_answer)
            .await
    }

    async fn turn_within(
        &mut self,
        limit: Duration,
        captions: &[&str],
        cancel: &CancellationToken,
        mut on_answer: impl FnMut(usize, Option<String>),
    ) -> Result<(), String> {
        let request = serde_json::to_string(captions).map_err(|_| FAILED)? + "\n";
        let child = self.child.0.as_mut().ok_or(FAILED)?;
        child.write(request.as_bytes()).map_err(|_| FAILED)?;
        let deadline = tokio::time::sleep(limit);
        tokio::pin!(deadline);
        loop {
            while let Some(line) = self.next_line() {
                if line == DONE {
                    self.last_used = Instant::now();
                    return Ok(());
                }
                if let Some((index, answer)) = parse(&line, captions.len()) {
                    on_answer(index, answer.ok());
                    deadline.as_mut().reset(tokio::time::Instant::now() + limit);
                }
            }
            if self.unread.len() > MAX_LINE_BYTES {
                return Err(FAILED.into());
            }
            tokio::select! {
                _ = cancel.cancelled() => return Err("translation.cancelled".into()),
                _ = &mut deadline => return Err("translation.timeout".into()),
                event = self.events.recv() => match event {
                    Some(CommandEvent::Stdout(bytes)) => self.unread.extend(bytes),
                    Some(CommandEvent::Terminated(_)) => {
                        self.child.0 = None;
                        return Err(FAILED.into());
                    }
                    Some(CommandEvent::Error(_)) | None => return Err(FAILED.into()),
                    Some(_) => {}
                }
            }
        }
    }

    fn next_line(&mut self) -> Option<Vec<u8>> {
        let end = self.unread.iter().position(|&b| b == b'\n')?;
        let mut line: Vec<u8> = self.unread.drain(..=end).collect();
        line.pop();
        Some(line)
    }

    pub(crate) fn idle_for(&self) -> Duration {
        self.last_used.elapsed()
    }

    /// Kills the sidecar and returns when it is gone and its memory is free.
    pub(crate) async fn end(mut self) {
        if self.child.0.is_none() {
            return;
        }
        self.child.kill();
        // `Terminated` arrives after the pipe readers finish and the process is reaped.
        while let Some(event) = self.events.recv().await {
            if matches!(event, CommandEvent::Terminated(_)) {
                return;
            }
        }
    }
}

/// A translator with `script` as its sidecar.
// The sidecar of the tests is a shell script.
#[cfg(all(test, unix))]
pub(crate) fn test_translator(script: &str) -> Translator {
    use tauri_plugin_shell::ShellExt;
    let app = tauri::test::mock_builder()
        .plugin(tauri_plugin_shell::init())
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    Translator::start(app.shell().command("/bin/sh").args(["-c", script])).unwrap()
}

// The sidecar of the tests is a shell script.
#[cfg(all(test, unix))]
mod tests {
    use super::{test_translator as start, *};

    /// The answers of a turn, and how it ended.
    async fn turn(
        translator: &mut Translator,
        limit: Duration,
        captions: &[&str],
        cancel: &CancellationToken,
    ) -> (Vec<Option<String>>, Result<(), String>) {
        let mut answers = vec![None; captions.len()];
        let keep = |index: usize, text| answers[index] = text;
        let result = translator.turn_within(limit, captions, cancel, keep).await;
        (answers, result)
    }

    fn is_alive(pid: u32) -> bool {
        let kill = std::process::Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .output()
            .unwrap();
        kill.status.success()
    }

    #[tokio::test]
    async fn one_process_answers_every_turn() {
        // It answers with its own process ID and with what it was asked, the second caption first.
        let mut translator = start(
            r#"while read -r turn; do case "$turn" in
'["会議 \"A\"","二"]') printf '{"index":1,"text":"two"}\n{"index":0,"te'; sleep 0.1; echo "xt\":\"$$\"}";;
'["三"]') echo '{"index":0,"error":"failed"}'; echo '{"index":7,"text":"none"}';;
*) echo "{\"index\":0,\"text\":\"$$\"}";;
esac; echo '{"done":true}'; done"#,
        );
        let token = CancellationToken::new();
        let two = ["会議 \"A\"", "二"];
        let (first, ended) = turn(&mut translator, LONGEST_WAIT, &two, &token).await;
        ended.unwrap();
        assert_eq!(first[1].as_deref(), Some("two"));
        let (failed, ended) = turn(&mut translator, LONGEST_WAIT, &["三"], &token).await;
        ended.unwrap();
        assert_eq!(failed, [None]);
        let (last, ended) = turn(&mut translator, LONGEST_WAIT, &["四"], &token).await;
        ended.unwrap();
        assert_eq!(last[0], first[0]);

        let pid = first[0].as_ref().unwrap().parse().unwrap();
        assert!(is_alive(pid));
        translator.end().await;
        assert!(!is_alive(pid), "the sidecar must be gone when end returns");
    }

    #[tokio::test]
    async fn a_turn_that_is_cancelled_or_takes_too_long_keeps_what_is_done() {
        let answer = r#"read -r turn; echo '{"index":1,"text":"two"}'; exec sleep 30"#;
        let done = [None, Some("two".to_string())];
        let token = CancellationToken::new();
        let mut translator = start(answer);
        let limit = Duration::from_secs(1);
        let (answers, ended) = turn(&mut translator, limit, &["一", "二"], &token).await;
        assert_eq!(ended.unwrap_err(), "translation.timeout");
        assert_eq!(answers, done);
        translator.end().await;

        let mut translator = start(answer);
        let mut answers = [None, None];
        let result = translator.turn(&["一", "二"], &token, |index, text| {
            answers[index] = text;
            token.cancel();
        });
        assert_eq!(result.await.unwrap_err(), "translation.cancelled");
        assert_eq!(answers, done);
        let ended = tokio::time::timeout(Duration::from_secs(3), translator.end()).await;
        assert!(ended.is_ok());
    }

    #[tokio::test]
    async fn a_sidecar_that_exits_or_writes_too_much_fails() {
        let token = CancellationToken::new();
        for script in [
            r#"echo '{"index":0,"text":"a"}'; exit 1"#,
            r#"awk 'BEGIN { printf "%70000s", "x" }'; exec sleep 30"#,
        ] {
            let mut translator = start(script);
            let (_, ended) = turn(&mut translator, LONGEST_WAIT, &["一"], &token).await;
            assert_eq!(ended.unwrap_err(), FAILED);
            translator.end().await;
        }
    }
}
