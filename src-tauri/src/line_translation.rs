//! Reads `mojiroku-llm --translate-lines` while it runs (ADR-0062): one JSON answer per line,
//! handed over as soon as it arrives. Nothing here logs or returns transcript or translation text.
use std::time::Duration;

use serde::Deserialize;
use tauri_plugin_shell::process::{Command, CommandEvent};
use tokio_util::sync::CancellationToken;

use crate::live_translation::ChildGuard;

const MAX_LINE_BYTES: usize = 64 * 1024;
const FAILED: &str = "error.translation.failed";

#[derive(Deserialize)]
struct Answer {
    index: usize,
    text: Option<String>,
    error: Option<String>,
}

/// The index and answer of one output line, or `None` for a line to skip.
fn parse(line: &[u8], count: usize) -> Option<(usize, Result<String, String>)> {
    let answer: Answer = serde_json::from_slice(line).ok()?;
    if answer.index >= count {
        return None;
    }
    match (answer.text, answer.error) {
        (Some(text), None) => Some((answer.index, Ok(text))),
        (None, Some(error)) => Some((answer.index, Err(error))),
        _ => None,
    }
}

/// Runs the sidecar and calls `on_answer(index, answer)` for each answer in output order.
/// The child is killed and reaped before this returns, however it ends.
// Used by the background transcript translation job (#40), which follows in its own issue.
#[allow(dead_code)]
pub(crate) async fn run_lines(
    command: Command,
    count: usize,
    idle: Duration,
    cancel: &CancellationToken,
    mut on_answer: impl FnMut(usize, Result<String, String>) -> Result<(), String>,
) -> Result<(), String> {
    if cancel.is_cancelled() {
        return Err("translation.cancelled".into());
    }
    let (mut events, child) = command
        .set_raw_out(true)
        .spawn()
        .map_err(|_| FAILED.to_string())?;
    let mut child = ChildGuard(Some(child));
    let mut buffer: Vec<u8> = Vec::new();
    let mut failure: Option<String> = None;
    let deadline = tokio::time::sleep(idle);
    tokio::pin!(deadline);
    // Hands over the complete lines in `buffer`; returns whether an answer was delivered.
    let mut deliver = |buffer: &mut Vec<u8>, failure: &mut Option<String>, last: bool| -> bool {
        let mut delivered = false;
        while failure.is_none() {
            let end = match buffer.iter().position(|&b| b == b'\n') {
                Some(end) => end,
                None if last && !buffer.is_empty() => buffer.len(),
                None => break,
            };
            if end > MAX_LINE_BYTES {
                *failure = Some(FAILED.into());
                break;
            }
            let line: Vec<u8> = buffer.drain(..(end + 1).min(buffer.len())).collect();
            let Some((index, answer)) = parse(&line[..end], count) else {
                continue;
            };
            if cancel.is_cancelled() {
                *failure = Some("translation.cancelled".into());
            } else if let Err(error) = on_answer(index, answer) {
                *failure = Some(error);
            } else {
                delivered = true;
            }
        }
        if failure.is_none() && buffer.len() > MAX_LINE_BYTES {
            *failure = Some(FAILED.into());
        }
        delivered
    };
    loop {
        tokio::select! {
            _ = cancel.cancelled(), if failure.is_none() => {
                failure = Some("translation.cancelled".into());
                child.kill();
            }
            _ = &mut deadline, if failure.is_none() => {
                failure = Some(FAILED.into());
                child.kill();
            }
            event = events.recv() => {
                match event {
                    Some(CommandEvent::Stdout(bytes)) if failure.is_none() => {
                        buffer.extend(bytes);
                        if deliver(&mut buffer, &mut failure, false) {
                            deadline.as_mut().reset(tokio::time::Instant::now() + idle);
                        }
                        if failure.is_some() { child.kill(); }
                    }
                    Some(CommandEvent::Error(_)) => {
                        if failure.is_none() { failure = Some(FAILED.into()); }
                        child.kill();
                    }
                    Some(CommandEvent::Terminated(status)) => {
                        child.0 = None;
                        // Terminated arrives after the pipe readers finish and the child is reaped.
                        if failure.is_none() && status.code == Some(0) {
                            deliver(&mut buffer, &mut failure, true);
                        }
                        if let Some(error) = failure { return Err(error); }
                        if status.code != Some(0) { return Err(FAILED.into()); }
                        return Ok(());
                    }
                    None => return Err(failure.unwrap_or_else(|| FAILED.into())),
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_shell::ShellExt;

    type Answers = Vec<(usize, Result<String, String>)>;
    const LONG: Duration = Duration::from_secs(10);

    fn test_app() -> tauri::App<tauri::test::MockRuntime> {
        tauri::test::mock_builder()
            .plugin(tauri_plugin_shell::init())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap()
    }

    fn shell(app: &tauri::App<tauri::test::MockRuntime>, script: &str) -> Command {
        app.shell().command("/bin/sh").args(["-c", script])
    }

    async fn run(script: &str, count: usize, idle: Duration) -> (Result<(), String>, Answers) {
        let app = test_app();
        let mut answers = Vec::new();
        let token = CancellationToken::new();
        let result = run_lines(shell(&app, script), count, idle, &token, |index, answer| {
            answers.push((index, answer));
            Ok(())
        })
        .await;
        (result, answers)
    }

    #[tokio::test]
    async fn answers_are_read_across_and_within_pieces() {
        // The second piece ends inside 「あ」(E3 81 82); the last piece holds several lines.
        let script = r#"printf '{"index":0,"te'; sleep 0.1; printf 'xt":"\343\201'; sleep 0.1
printf '\202"}\n{"index":1,"error":"failed"}\nnot json\n{"index":2,"text":"x"}\n{"index":1,"text":"b"}'"#;
        let (result, answers) = run(script, 2, LONG).await;
        assert_eq!(result, Ok(()));
        assert_eq!(
            answers,
            vec![
                (0, Ok("あ".into())),
                (1, Err("failed".into())),
                (1, Ok("b".into()))
            ]
        );
    }

    #[tokio::test]
    async fn exit_codes_start_failures_and_long_lines() {
        let (result, answers) = run(r#"echo '{"index":0,"text":"a"}'; exit 1"#, 1, LONG).await;
        assert_eq!((result.unwrap_err().as_str(), answers.len()), (FAILED, 1));
        let (result, _) = run(r#"awk 'BEGIN { printf "%70000s\n", "x" }'"#, 1, LONG).await;
        assert_eq!(result.unwrap_err(), FAILED);
        let app = test_app();
        let missing = app.shell().command("/nonexistent/mojiroku-llm");
        let token = CancellationToken::new();
        let result = run_lines(missing, 1, LONG, &token, |_, _| Ok(())).await;
        assert_eq!(result.unwrap_err(), FAILED);
    }

    #[tokio::test]
    async fn idle_time_restarts_at_every_answer() {
        let script =
            r#"for i in 0 1 2 3; do sleep 0.2; echo "{\"index\":$i,\"text\":\"a\"}"; done"#;
        let (result, answers) = run(script, 4, Duration::from_millis(600)).await;
        assert_eq!(result, Ok(()));
        assert_eq!(answers.len(), 4);
        let (result, _) = run("exec sleep 30", 1, Duration::from_millis(50)).await;
        assert_eq!(result.unwrap_err(), FAILED);
    }

    #[tokio::test]
    async fn callback_errors_end_the_run() {
        let app = test_app();
        let token = CancellationToken::new();
        let script = r#"echo '{"index":0,"text":"a"}'; exec sleep 30"#;
        let result = run_lines(shell(&app, script), 1, LONG, &token, |_, _| {
            Err("save failed".into())
        });
        let result = tokio::time::timeout(Duration::from_secs(3), result).await;
        assert_eq!(result.unwrap().unwrap_err(), "save failed");
    }

    #[tokio::test]
    async fn cancellation_stops_answers_and_reaps_the_child() {
        let marker = std::env::temp_dir().join(format!("mojiroku-lines-{}", uuid::Uuid::new_v4()));
        let script = format!(
            r#"echo $$ > '{}'; printf '{{"index":0,"text":"a"}}\n{{"index":1,"text":"b"}}\n'; exec sleep 30"#,
            marker.display()
        );
        let app = test_app();
        let token = CancellationToken::new();
        let mut calls = 0;
        let result = run_lines(shell(&app, &script), 2, LONG, &token, |_, _| {
            calls += 1;
            token.cancel();
            Ok(())
        });
        let result = tokio::time::timeout(Duration::from_secs(3), result).await;
        assert_eq!(result.unwrap().unwrap_err(), "translation.cancelled");
        assert_eq!(calls, 1);
        let pid = std::fs::read_to_string(&marker).unwrap();
        let alive = std::process::Command::new("/bin/kill")
            .args(["-0", pid.trim()])
            .output()
            .unwrap();
        assert!(
            !alive.status.success(),
            "the child must be reaped before returning"
        );
        std::fs::remove_file(marker).unwrap();
    }
}
