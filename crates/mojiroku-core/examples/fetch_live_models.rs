//! Dev CLI: download the models live transcription needs (the default Whisper model and the
//! VAD model) into a models folder, checked against their pinned hashes, as the app does on
//! its first run.
//!
//! The meeting part of the app E2E (eval/app/run.py --part meeting) runs on its own runner.
//! When the cached models miss, nothing else would download Whisper before the meeting starts,
//! and the live transcript then stays empty (live_stt::run_worker). CI runs this first.
//!
//! Usage: cargo run --release --locked -p mojiroku-core --example fetch_live_models -- <models_dir>

use std::path::PathBuf;

fn main() {
    let models_dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: fetch_live_models <models_dir>"),
    );
    std::fs::create_dir_all(&models_dir).expect("create the models folder");
    mojiroku_core::models::ensure_live_transcription_models(&models_dir, None)
        .expect("download the live transcription models");
    println!(
        "live transcription models ready in {}",
        models_dir.display()
    );
}
