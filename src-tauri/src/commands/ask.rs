//! A question about one recording, answered by the local summary model (Issue #409, part of #37), or about
//! the minutes of several (ADR-0096).
//!
//! Nothing is stored: neither the question nor the answer goes into the database or the log.

use super::load_settings;
use super::transcription::{run_summary_model, until_cancelled, SidecarStop, SummaryModelRun};
use mojiroku_core::store::SqliteStore;
use mojiroku_core::summarize::{answer, meetings, question};
use tauri::{AppHandle, State};

/// The most tokens an answer may have.
const ASK_MAX_TOKENS: u32 = 600;

/// What `ask_recording` ends with after `cancel_ask`. Not a key, so the screen shows nothing.
pub(crate) const ASK_CANCELLED: &str = "ask.cancelled";

/// One stop flag per recording or set of recordings, apart from the summaries' (`SummarizeCancels`).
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

/// The trimmed question, or the error for an empty or too long one.
fn trimmed(question: &str) -> Result<&str, String> {
    let question = question.trim();
    if question.is_empty() {
        return Err("error.ask.empty".into());
    }
    if question.chars().count() > question::MAX_QUESTION_CHARS {
        return Err("error.ask.too_long".into());
    }
    Ok(question)
}

/// [`trimmed`], or the error for a recording without a transcript.
fn check_question<'a>(
    question: &'a str,
    transcript: &mojiroku_core::Transcript,
) -> Result<&'a str, String> {
    let question = trimmed(question)?;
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
            unasked: false,
        };
        let (stdout, omitted) = run_summary_model(&app, &cfg, run, &stop)
            .await
            .map_err(failed)?;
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

fn failed(e: String) -> String {
    e.replacen(
        "error.summarize.sidecar_failed",
        "error.ask.sidecar_failed",
        1,
    )
}

/// The key of a question about several recordings, as `meetingsKey` in asks.ts. Also one chosen recording has
/// another key than a question on its own page.
fn key_of(meetings: &[AskedMeeting]) -> String {
    let ids = meetings.iter().map(|m| format!("+{}", m.recording_id));
    ids.collect()
}

/// Whether the question under `key` is about this recording, alone or among others.
pub(crate) fn is_about(key: &str, recording_id: &str) -> bool {
    key.split('+').any(|id| id == recording_id)
}

/// A recording of a question about several, with the day and the title that the screen shows.
#[derive(serde::Deserialize)]
pub(crate) struct AskedMeeting {
    recording_id: String,
    day: String,
    title: String,
    /// `day` is the one on which the file was added.
    imported: bool,
}

#[derive(serde::Serialize)]
pub(crate) struct AnsweringMeeting {
    /// As in the brackets of the answer.
    number: usize,
    recording_id: String,
    /// The transcript was changed after these minutes were made.
    stale: bool,
}

#[derive(serde::Serialize)]
pub(crate) struct MeetingsAnswer {
    text: String,
    found: bool,
    meetings: Vec<AnsweringMeeting>,
    /// How many of the oldest meetings the model did not read, because there were too many.
    left_out: usize,
    /// The model did not read a part of the others: the minutes were longer than the estimate allows.
    cut: bool,
}

/// Answers `question` from the minutes of `meetings`, the oldest first, always with the local summary model.
/// `cancel_ask` and the progress take [`key_of`] for the recording.
#[tauri::command]
pub(crate) async fn ask_meetings(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    cancels: State<'_, AskCancels>,
    meetings: Vec<AskedMeeting>,
    question: String,
) -> Result<MeetingsAnswer, String> {
    let key = key_of(&meetings);
    let ticket = cancels.0.begin(&key);
    let question = trimmed(&question)?.to_owned();
    let mut read = Vec::new();
    for m in meetings {
        let content = store
            .minutes_text(&m.recording_id)
            .map_err(|e| e.to_string())?;
        if let Some((content, stale)) = content {
            let minutes = meetings::MeetingMinutes {
                day: m.day,
                title: m.title,
                content,
                imported: m.imported,
            };
            read.push(((m.recording_id, stale), minutes));
        }
    }
    let sizes: Vec<usize> = read.iter().map(|(_, m)| m.size()).collect();
    let left_out = read.len() - meetings::fitting(&sizes);
    let (ids, minutes): (Vec<_>, Vec<_>) = read.into_iter().skip(left_out).unzip();
    if minutes.is_empty() {
        return Err("error.ask.no_minutes".into());
    }
    let cfg = load_settings(&app)?;
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());

    let sidecar_running = std::sync::atomic::AtomicBool::new(false);
    let stop = SidecarStop {
        ticket: &ticket,
        running: &sidecar_running,
    };
    let work = async {
        let run = SummaryModelRun {
            recording_id: &key,
            event: "ask://progress",
            stage: "ask",
            prompt: meetings::build_meetings_prompt(&minutes, &question, lang),
            lang,
            max_tokens: Some(ASK_MAX_TOKENS),
            unasked: false,
        };
        let (stdout, omitted) = run_summary_model(&app, &cfg, run, &stop)
            .await
            .map_err(failed)?;
        // A stop that lands after the model has finished still ends the question.
        stop.ticket.check().map_err(|_| ASK_CANCELLED.to_string())?;
        let raw = mojiroku_core::summarize::tidy_local_output(&stdout);
        let answer = meetings::parse_meetings_answer(&raw, ids.len(), lang);
        if answer.text.is_empty() {
            return Err("error.ask.no_answer".to_string());
        }
        Ok::<_, String>(MeetingsAnswer {
            text: answer.text,
            found: answer.found,
            meetings: answer
                .meetings
                .into_iter()
                .map(|number| {
                    let (recording_id, stale) = ids[number - 1].clone();
                    AnsweringMeeting {
                        number,
                        recording_id,
                        stale,
                    }
                })
                .collect(),
            left_out,
            cut: omitted.is_some(),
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
    fn a_question_about_several_is_about_each_of_them() {
        let meeting = |id: &str| AskedMeeting {
            recording_id: id.into(),
            day: String::new(),
            title: String::new(),
            imported: false,
        };
        let key = key_of(&[meeting("ab"), meeting("c")]);
        assert_eq!(key, "+ab+c");
        assert!(is_about(&key, "ab") && is_about(&key, "c") && is_about("a", "a"));
        assert!(!is_about(&key, "a") && !is_about("a", "ab"));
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
