//! The app's prompts and answer parsing for `eval/summary/run.py`, without a database.
//!
//! ```text
//! summary_eval_cli prompt   <ja|en> <transcript.txt> <template id> [<number of a speaker>=<name>]...
//! summary_eval_cli question <ja|en> <transcript.txt> <question>
//! summary_eval_cli minutes  <ja|en> <transcript.txt> <template id> < model output (JSON)
//! summary_eval_cli answer   <ja|en> <transcript.txt> < model output (JSON)
//! summary_eval_cli sources  <ja|en> <transcript.txt> < minutes (the line of each decision and to-do)
//! ```
//!
//! A line of the transcript is `mm:ss 話者1: text` or `mm:ss Speaker 1: text`.
use mojiroku_core::lang::Lang;
use mojiroku_core::summarize::{
    answer, build_prompt_with_names, finish_summary, format_clock, line_starts, minutes, question,
    source_line::source_line, template_by_id, tidy_local_output,
};
use mojiroku_core::{Segment, Speaker, Transcript};

fn parse_line(idx: usize, line: &str) -> Option<Segment> {
    let (time, rest) = line.split_once(' ')?;
    let (minutes, seconds) = time.split_once(':')?;
    let start_ms = (minutes.parse::<u64>().ok()? * 60 + seconds.parse::<u64>().ok()?) * 1000;
    let (speaker, text) = rest.split_once(": ")?;
    let number = speaker
        .strip_prefix("話者")
        .or_else(|| speaker.strip_prefix("Speaker "))?;
    Some(Segment {
        idx: idx as u32,
        start_ms,
        end_ms: start_ms + 1000,
        text: text.into(),
        speaker_id: Some(format!("S{number}")),
    })
}

fn read_transcript(path: &str) -> Transcript {
    let text = std::fs::read_to_string(path).expect("read the transcript");
    let segments = text
        .lines()
        .enumerate()
        .map(|(i, l)| parse_line(i, l).unwrap_or_else(|| panic!("line {}: {l}", i + 1)))
        .collect();
    Transcript {
        segments,
        language: None,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let lang = Lang::from_code(args.get(1).expect("ja or en"));
    let model_output = || {
        let raw = std::io::read_to_string(std::io::stdin()).expect("read the model output");
        tidy_local_output(&raw)
    };
    match args[..] {
        ["prompt", _, path, template, ref names @ ..] => {
            let speaker = |arg: &&str| {
                let (number, name) = arg.split_once('=').expect("<number>=<name>");
                Speaker {
                    id: format!("S{number}"),
                    label: String::new(),
                    display_name: Some(name.into()),
                }
            };
            let speakers: Vec<Speaker> = names.iter().map(speaker).collect();
            let (transcript, template) = (read_transcript(path), template_by_id(template, lang));
            print!(
                "{}",
                build_prompt_with_names(&transcript, &speakers, &template, lang)
            );
        }
        ["question", _, path, ask] => {
            let transcript = read_transcript(path);
            print!(
                "{}",
                question::build_question_prompt(&transcript, &[], ask, lang)
            );
        }
        ["minutes", _, path, template] => {
            // As the app saves it, without the due times copied from the transcript.
            let starts = line_starts(&read_transcript(path), None);
            let summary = finish_summary(&template_by_id(template, lang), model_output(), &starts);
            let parsed = serde_json::json!({
                "decisions": minutes::parse_decisions(&summary.content),
                "todos": summary.action_items,
                "text": summary.content,
            });
            println!("{parsed}");
        }
        ["answer", _, path] => {
            let parsed = answer::parse_answer(&model_output(), &read_transcript(path), &[], lang);
            println!("{}", serde_json::to_string(&parsed).expect("json"));
        }
        ["sources", _, path] => {
            let (minutes, segments) = (model_output(), read_transcript(path).segments);
            let todos = minutes::parse_action_items(&minutes);
            let items = minutes::parse_decisions(&minutes).into_iter();
            for item in items.chain(todos.into_iter().map(|todo| todo.text)) {
                let line = source_line(&item, &segments, &[]).map(|i| &segments[i]);
                let time = line.map_or("--:--".into(), |line| format_clock(line.start_ms));
                println!("{time} {item} | {}", line.map_or("", |line| &line.text));
            }
        }
        _ => panic!("usage: see the top of this file"),
    }
}
