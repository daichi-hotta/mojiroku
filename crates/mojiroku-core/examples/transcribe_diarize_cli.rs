//! Development and E2E CLI for transcription with diarization.
//!
//! `cargo run --release --example transcribe_diarize_cli -- AUDIO [models_dir] [lang] [out.json]`
//!
//! Run Whisper and Sherpa in one process and check that Whisper still produces segments
//! (ADR-0009). Use ja (default), en or auto. Supply out.json to export speaker segments for
//! eval/diarization/turns. Set MOJIROKU_DEBUG_TURNS to a file path to export speaker turns too.
//!
//! Options for eval/pipeline CI (Issue #171)
//!
//! - `--whisper-file NAME` selects a small model in models_dir. Supply and verify any file
//!   outside the catalog yourself. Missing files fail immediately.
//! - `--allow-empty` accepts silent clips (ADR-0031).
//! - `--summary-prompt PATH` writes the app's minutes prompt for use by mojiroku-llm.
//! - `--terms a,b` supplies terms before each Whisper window (ADR-0059).

fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn take_value(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    args.remove(i);
    assert!(i < args.len(), "{name} needs a value");
    Some(args.remove(i))
}

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let whisper_file = take_value(&mut args, "--whisper-file");
    let summary_prompt = take_value(&mut args, "--summary-prompt");
    let allow_empty = take_flag(&mut args, "--allow-empty");
    let terms = take_value(&mut args, "--terms");
    let audio = args
        .get(1)
        .expect("usage: transcribe_diarize_cli <audio> [models_dir] [lang] [out.json] [--whisper-file <name>] [--allow-empty] [--summary-prompt <path>] [--terms <a,b>]");
    let models_dir = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| "/tmp/mojiroku-models".to_string());
    let lang_arg = args.get(3).map(String::as_str).unwrap_or("ja");
    let stt_lang = if lang_arg == "auto" {
        None
    } else {
        Some(lang_arg)
    };
    let lang = mojiroku_core::lang::Lang::from_code(if lang_arg == "en" { "en" } else { "ja" });
    let terms: Vec<String> = terms
        .as_deref()
        .map(|list| list.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let mut options = mojiroku_core::TranscriptionOptions {
        language: stt_lang,
        terms: &terms,
        ..Default::default()
    };
    if let Some(file) = whisper_file {
        let path = std::path::Path::new(&models_dir).join(&file);
        assert!(
            path.is_file(),
            "--whisper-file: {} not found (it is never downloaded)",
            path.display()
        );
        // A single invocation per process makes this leak acceptable.
        options.model = Box::leak(Box::new(mojiroku_core::models::WhisperModel {
            file: Box::leak(file.into_boxed_str()),
            label: "custom",
            size_bytes: 0,
            sha256: "",
        }));
    }
    let on_progress = |stage: &str, done: u64, total: Option<u64>| {
        eprintln!("[{stage}] done={done} total={total:?}");
    };
    let (transcript, speakers, _embeddings) =
        mojiroku_core::transcribe_and_diarize_file_with_options(
            std::path::Path::new(audio),
            std::path::Path::new(&models_dir),
            options,
            lang,
            Some(&on_progress),
        )
        .expect("transcribe+diarize failed");
    println!(
        "--- 同居実走 OK: STT {} セグメント / 話者 {} ---",
        transcript.segments.len(),
        speakers.len()
    );
    assert!(
        allow_empty || !transcript.segments.is_empty(),
        "whisper が 0 セグメント化（同居で壊れた可能性）"
    );
    for s in &speakers {
        println!("  {} = {}", s.id, s.label);
    }
    println!("--- 話者付きセグメント ---");
    for s in &transcript.segments {
        println!(
            "  [{:>7.2}-{:>7.2}] {:<3} {}",
            s.start_ms as f64 / 1000.0,
            s.end_ms as f64 / 1000.0,
            s.speaker_id.as_deref().unwrap_or("?"),
            s.text.trim()
        );
    }
    if let Some(out) = args.get(4) {
        std::fs::write(
            out,
            serde_json::to_vec_pretty(&transcript.segments).expect("json"),
        )
        .expect("write out.json");
    }
    if let Some(path) = summary_prompt {
        let template = mojiroku_core::summarize::template_by_id("minutes", lang);
        let prompt = mojiroku_core::summarize::build_prompt(&transcript, &template, lang);
        std::fs::write(path, prompt).expect("write summary prompt");
    }
}
