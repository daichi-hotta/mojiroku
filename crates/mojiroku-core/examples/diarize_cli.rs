//! Development and E2E diarization CLI.
//!
//! `cargo run --release --example diarize_cli -- AUDIO [models_dir] [--nemotron <mojiroku-stt>]`
//! `cargo run --release --example diarize_cli -- AUDIO [models_dir] --speakers <number>`
//!
//! Print consolidated speaker turns for visual checks on real meetings (ADR-0009).

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut option = |name: &str| {
        args.iter().position(|a| a == name).map(|i| {
            args.remove(i);
            assert!(i < args.len(), "{name} needs a value");
            args.remove(i)
        })
    };
    // The path of the program that runs Nemotron (ADR-0067). Without it, pyannote.
    let helper = option("--nemotron").map(std::path::PathBuf::from);
    // How many people speak. Only pyannote takes a number (#482).
    let num_speakers = option("--speakers").map(|n| match n.parse::<u16>() {
        Ok(n) if n > 0 => n,
        _ => panic!("--speakers needs a number from 1, got {n}"),
    });
    assert!(
        helper.is_none() || num_speakers.is_none(),
        "--speakers works only with pyannote, not with --nemotron"
    );
    let usage =
        "usage: diarize_cli <audio> [models_dir] [--nemotron <mojiroku-stt> | --speakers <number>]";
    // A misspelled option must not measure the default way without a word.
    if let Some(unknown) = args.iter().find(|a| a.starts_with("--")).or(args.get(2)) {
        panic!("unknown argument {unknown}\n{usage}");
    }
    let audio = args.first().expect(usage);
    let models_dir = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "/tmp/mojiroku-models".to_string());
    let engine = match helper {
        Some(_) => mojiroku_core::models::DiarizationEngine::Nemotron,
        None => mojiroku_core::models::DiarizationEngine::Pyannote,
    };

    let on_progress = |stage: &str, done: u64, total: Option<u64>| {
        eprintln!("[{stage}] done={done} total={total:?}");
    };

    let t0 = std::time::Instant::now();
    let audio = std::path::Path::new(audio);
    let models_dir = std::path::Path::new(&models_dir);
    let lang = mojiroku_core::lang::Lang::Ja;
    let r = match num_speakers {
        Some(n) => mojiroku_core::diarize_file_with_num_speakers(
            audio,
            models_dir,
            n,
            lang,
            Some(&on_progress),
        ),
        None => mojiroku_core::diarize_file(
            audio,
            models_dir,
            engine,
            helper.as_deref(),
            lang,
            Some(&on_progress),
        ),
    }
    .expect("diarize failed");
    let el = t0.elapsed().as_secs_f32();

    let way = match (engine, num_speakers) {
        (mojiroku_core::models::DiarizationEngine::Nemotron, _) => "Nemotron".to_string(),
        (_, Some(n)) => format!("pyannote、{n} 人を指定"),
        (_, None) => "pyannote、しきい値".to_string(),
    };
    println!(
        "--- DIARIZATION ({way}): 話者数 {} / ターン {} （処理 {:.0}s）---",
        r.speakers.len(),
        r.turns.len(),
        el
    );
    for s in &r.speakers {
        println!("  speaker {} = {}", s.id, s.label);
    }
    // Total duration per speaker
    use std::collections::BTreeMap;
    let mut dur: BTreeMap<&str, u64> = BTreeMap::new();
    for t in &r.turns {
        *dur.entry(t.speaker_id.as_str()).or_insert(0) += t.end_ms - t.start_ms;
    }
    print!("  尺(秒): ");
    for (spk, ms) in &dur {
        print!("{}={:.0} ", spk, *ms as f64 / 1000.0);
    }
    println!();
    println!("--- ターン ---");
    for t in &r.turns {
        println!(
            "  {:>7.2} -- {:>7.2}  {}",
            t.start_ms as f64 / 1000.0,
            t.end_ms as f64 / 1000.0,
            t.speaker_id
        );
    }
}
