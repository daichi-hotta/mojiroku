//! Development and E2E diarization CLI.
//!
//! `cargo run --release --example diarize_cli -- AUDIO [models_dir] [--nemotron <mojiroku-stt>]`
//!
//! Print consolidated speaker turns for visual checks on real meetings (ADR-0009).

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // The path of the program that runs Nemotron (ADR-0067). Without it, the standard way.
    let helper = args.iter().position(|a| a == "--nemotron").map(|i| {
        args.remove(i);
        std::path::PathBuf::from(args.remove(i))
    });
    let audio = args
        .first()
        .expect("usage: diarize_cli <audio> [models_dir] [--nemotron <mojiroku-stt>]");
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
    let r = mojiroku_core::diarize_file(
        std::path::Path::new(audio),
        std::path::Path::new(&models_dir),
        engine,
        helper.as_deref(),
        mojiroku_core::lang::Lang::Ja,
        Some(&on_progress),
    )
    .expect("diarize failed");
    let el = t0.elapsed().as_secs_f32();

    println!(
        "--- DIARIZATION: 話者数 {} / ターン {} （処理 {:.0}s）---",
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
