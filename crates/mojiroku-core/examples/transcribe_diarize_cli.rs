//! E2E / 開発用 CLI: 音声ファイル → 文字起こし＋話者分離（話者付き Transcript）。
//! 使い方: cargo run --release --example transcribe_diarize_cli -- <audio> [models_dir] [lang] [out.json]
//!   [--whisper-file <name>] [--allow-empty] [--summary-prompt <path>]
//!
//! whisper(STT) → sherpa(diarization) を 1 プロセスで走らせる＝同居の実走確認も兼ねる
//! （whisper が 0 セグメント化しないこと。ADR-0009 の最終確認）。
//! `lang` は ja（既定）/ en / auto。`out.json` を渡すと話者付きセグメントを JSON で書き出す
//! （eval/diarization/turns の評価用）。`MOJIROKU_DEBUG_TURNS=<path>` で話者分離のターンも出る。
//!
//! CI のパイプライン E2E（eval/pipeline、Issue #171）向けのオプション:
//! - `--whisper-file <name>`: `models_dir` に置いた小さい Whisper モデルを使う。カタログ外の
//!   ファイルは DL しない（ハッシュ検証は置いた側の責任）ので、無ければ即失敗する。
//! - `--allow-empty`: 0 セグメントでも失敗にしない（無音クリップの確認用、ADR-0031）。
//! - `--summary-prompt <path>`: 本体と同じ `summarize::build_prompt`（議事録テンプレート）で
//!   組んだ要約プロンプトを書き出す。mojiroku-llm sidecar にそのまま渡せる。
//! - `--terms <a,b>`: カンマ区切りの用語を毎回の音声窓の前に Whisper へ渡す（ADR-0059）。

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
        // 1 プロセス 1 回きりなので leak でよい（TranscriptionOptions は &'static を取る）。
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
