//! Evaluation CLI for two-track meetings: STT on the mic and system tracks, the mic crosstalk
//! filter (ADR-0050), then the product's track merge. Speaker separation is skipped: the text
//! and the crosstalk decision do not depend on it, and it would double the run time.
//! Usage: meeting_cli <mic.wav> <system.wav> <models_dir> <lang|auto|mixed> <mic_offset_ms>
//!        [default|greedy|beam5] [--model <catalog-file>] [--helper <path of mojiroku-stt>]
//!        [--live <run.json>]
//! `--live` adds the words that only the live captions have (ADR-0077). It takes the output of the
//! test `replay_a_conversation` for the same two tracks. Both outputs then have the added words.
//! Prints one JSON object on stdout with the filtered merge (`transcript`) and the same
//! Whisper output merged without the filter (`unfiltered_transcript`), so one run scores
//! both. Diagnostics stay on stderr.

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let usage =
        "usage: meeting_cli <mic> <system> <models_dir> <lang> <mic_offset_ms> [decoder] [--model f]";
    let (mic_path, system_path, models_dir) = (
        Path::new(args.get(1).expect(usage)),
        Path::new(args.get(2).expect(usage)),
        Path::new(args.get(3).expect(usage)),
    );
    let language = match args.get(4).expect(usage).as_str() {
        "auto" => None,
        other => Some(other.to_string()),
    };
    let mic_offset_ms: i64 = args
        .get(5)
        .expect(usage)
        .parse()
        .expect("mic_offset_ms must be an integer");
    use mojiroku_core::stt::{DecodingStrategy, FILE_DECODING};
    let decoding = match args.get(6).map(String::as_str).unwrap_or("default") {
        "default" => FILE_DECODING,
        "greedy" => DecodingStrategy::Greedy,
        "beam5" => DecodingStrategy::BeamSearch5,
        _ => panic!("decoder must be default, greedy, or beam5"),
    };
    let mut model = mojiroku_core::models::select_whisper_model(None);
    let mut helper = None;
    let mut live: Vec<mojiroku_core::store::SavedLiveCaption> = Vec::new();
    let mut flags = args.iter().skip(7);
    while let Some(flag) = flags.next() {
        match flag.as_str() {
            "--model" => {
                let file = flags.next().expect("--model needs a catalog file name");
                model = mojiroku_core::models::WHISPER_MODELS
                    .iter()
                    .find(|model| model.file == file)
                    .expect("unknown model; use a catalog file name");
            }
            "--helper" => {
                helper = Some(std::path::PathBuf::from(
                    flags.next().expect("--helper needs a path"),
                ))
            }
            "--live" => {
                let path = flags.next().expect("--live needs a path");
                let json = std::fs::read(path).expect("cannot read the live captions");
                let mut run: serde_json::Value = serde_json::from_slice(&json).expect("not JSON");
                let lines = run["snapshots"].as_array_mut().and_then(|all| all.pop());
                let mut lines = lines.expect("no captions")["lines"].take();
                for line in lines.as_array_mut().expect("no lines") {
                    line["caption_id"] = line["id"].take();
                }
                live = serde_json::from_value(lines).expect("not a list of live captions");
            }
            _ => panic!("unknown option: {flag}"),
        }
    }
    let options = mojiroku_core::TranscriptionOptions {
        language: language.as_deref(),
        model,
        decoding,
        helper: helper.as_deref(),
        ..Default::default()
    };
    let on_progress = |stage: &str, done: u64, total: Option<u64>| {
        eprintln!("[{stage}] done={done} total={total:?}");
    };

    // The test writes the time of each track, not of the recording.
    let [mic_captions, system_captions] = mojiroku_core::store::captions_by_track(&live, 0);

    let started = std::time::Instant::now();
    let system = mojiroku_core::transcribe_file_with_options(
        system_path,
        models_dir,
        mojiroku_core::TranscriptionOptions {
            live_captions: &system_captions,
            ..options
        },
        Some(&on_progress),
    )
    .expect("system track transcription failed");
    let (mut mic, talk_ms) = mojiroku_core::transcribe_file_with_pauses(
        mic_path,
        models_dir,
        options,
        Some(&on_progress),
        true,
    )
    .expect("mic track transcription failed");
    let mut unfiltered_mic = mic.clone();
    mojiroku_core::combine::add_missing_words(&mut unfiltered_mic, &mic_captions);
    // Same condition as transcribe_meeting_dual_track_with_options.
    let report = if system.segments.is_empty() {
        mojiroku_core::combine::add_missing_words(&mut mic, &mic_captions);
        None
    } else {
        mojiroku_core::crosstalk::filter_mic_track(
            &mut mic,
            &mic_captions,
            mic_path,
            system_path,
            mic_offset_ms,
        )
        .expect("crosstalk filter failed")
    };
    for track in [&mut unfiltered_mic, &mut mic] {
        mojiroku_core::stt::cut_long_pauses(track, &talk_ms);
    }
    let lang = mojiroku_core::lang::Lang::from_code("ja");
    let merge = |mic, system| {
        mojiroku_core::merge::merge_tracks(mic, system, Vec::new(), lang, mic_offset_ms).0
    };
    let unfiltered = merge(unfiltered_mic, system.clone());
    let transcript = merge(mic, system);
    println!(
        "{}",
        serde_json::json!({
            "transcript": transcript,
            "unfiltered_transcript": unfiltered,
            "pipeline_seconds": started.elapsed().as_secs_f64(),
            "whisper_model": model.file,
            "crosstalk": report.map(|r| serde_json::json!({
                "own_voice_dbfs": r.own_voice_dbfs,
                "dropped": r.dropped,
                "kept": r.kept,
                "sentences": r.sentences,
            })),
        })
    );
}
