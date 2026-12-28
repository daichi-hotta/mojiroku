//! A question about one recording, answered by the local summary model (Issue #409, part of #37).
//!
//! Nothing is stored: neither the question nor the answer goes into the database or the log.

use super::load_settings;
use super::transcription::{run_summary_model, until_cancelled, SidecarStop, SummaryModelRun};
use mojiroku_core::store::SqliteStore;
use mojiroku_core::summarize::{answer, question};
use tauri::{AppHandle, State};

/// The most tokens an answer may have.
const ASK_MAX_TOKENS: u32 = 600;

/// What `ask_recording` ends with after `cancel_ask`. Not a key, so the screen shows nothing.
pub(crate) const ASK_CANCELLED: &str = "ask.cancelled";

/// One stop flag per recording, apart from the summaries' (`SummarizeCancels`).
#[derive(Default)]
pub(crate) struct AskCancels(pub(crate) mojiroku_core::cancel::Registry);

/// The part of the transcript the model did not read.
#[derive(serde::Serialize)]
pub(crate) struct Omitted {
    start_ms: u64,
    end_ms: u64,
}

#[derive(serde::Serialize)]
pub(crate) struct AskAnswer {
    #[serde(flatten)]
    answer: answer::Answer,
    omitted: Option<Omitted>,
}

/// The trimmed question, or the error for an empty or too long question or a recording
/// without a transcript.
fn check_question<'a>(
    question: &'a str,
    transcript: &mojiroku_core::Transcript,
) -> Result<&'a str, String> {
    let question = question.trim();
    if question.is_empty() {
        return Err("error.ask.empty".into());
    }
    if question.chars().count() > question::MAX_QUESTION_CHARS {
        return Err("error.ask.too_long".into());
    }
    if transcript.segments.is_empty() {
        return Err("error.ask.no_transcript".into());
    }
    Ok(question)
}

/// Answers `question` from the stored transcript of `recording_id`, always with the local
/// summary model, also when summaries go to a provider.
#[tauri::command]
pub(crate) async fn ask_recording(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    cancels: State<'_, AskCancels>,
    recording_id: String,
    question: String,
) -> Result<AskAnswer, String> {
    // First, so that `cancel_ask` right after sending finds the question.
    let ticket = cancels.0.begin(&recording_id);
    let detail = store
        .get_recording_detail(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "error.recording.not_found".to_string())?;
    let question = check_question(&question, &detail.transcript)?.to_owned();
    let cfg = load_settings(&app)?;
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());

    let sidecar_running = std::sync::atomic::AtomicBool::new(false);
    let stop = SidecarStop {
        ticket: &ticket,
        running: &sidecar_running,
    };
    let transcript = detail.transcript;
    let speakers = detail.speakers;
    let work = async {
        let run = SummaryModelRun {
            recording_id: &recording_id,
            event: "ask://progress",
            stage: "ask",
            prompt: question::build_question_prompt(&transcript, &speakers, &question, lang),
            lang,
            max_tokens: Some(ASK_MAX_TOKENS),
            gives_way: false,
        };
        let (stdout, omitted) = run_summary_model(&app, &cfg, run, &stop)
            .await
            .map_err(|e| {
                e.replacen(
                    "error.summarize.sidecar_failed",
                    "error.ask.sidecar_failed",
                    1,
                )
            })?;
        // A stop that lands after the model has finished still ends the question.
        stop.ticket.check().map_err(|_| ASK_CANCELLED.to_string())?;
        let raw = mojiroku_core::summarize::tidy_local_output(&stdout);
        let answer = answer::parse_answer(&raw, &transcript, &speakers, lang);
        if answer.text.is_empty() {
            return Err("error.ask.no_answer".to_string());
        }
        let omitted = omitted.and_then(|(start, end)| {
            question::omitted_from_question(&transcript, &speakers, &question, lang, start, end)
        });
        Ok::<_, String>(AskAnswer {
            answer,
            omitted: omitted.map(|(start_ms, end_ms)| Omitted { start_ms, end_ms }),
        })
    };
    until_cancelled(&stop, ASK_CANCELLED, work).await
}

/// Stops a running question. `false` when none was running.
#[tauri::command]
pub(crate) fn cancel_ask(cancels: State<'_, AskCancels>, recording_id: String) -> bool {
    cancels.0.cancel(&recording_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mojiroku_core::{Segment, Transcript};

    fn transcript(lines: usize) -> Transcript {
        Transcript {
            segments: (0..lines)
                .map(|i| Segment {
                    idx: i as u32,
                    start_ms: i as u64 * 1000,
                    end_ms: i as u64 * 1000 + 900,
                    text: "決まりました".into(),
                    speaker_id: None,
                })
                .collect(),
            language: None,
        }
    }

    #[test]
    fn check_question_trims_a_valid_question() {
        assert_eq!(check_question("  いつ？ \n", &transcript(1)), Ok("いつ？"));
    }

    #[test]
    fn check_question_refuses_blank_too_long_and_no_transcript() {
        let t = transcript(1);
        for blank in ["", "   ", "\n\t　"] {
            assert_eq!(check_question(blank, &t), Err("error.ask.empty".into()));
        }
        let longest = "あ".repeat(question::MAX_QUESTION_CHARS);
        assert_eq!(check_question(&longest, &t), Ok(longest.as_str()));
        let too_long = format!("{longest}あ");
        assert_eq!(
            check_question(&too_long, &t),
            Err("error.ask.too_long".into())
        );
        assert_eq!(
            check_question("いつ？", &transcript(0)),
            Err("error.ask.no_transcript".into())
        );
        // The question is checked before the transcript.
        assert_eq!(
            check_question(" ", &transcript(0)),
            Err("error.ask.empty".into())
        );
    }
}
