//! Run a speech model once on made-up sound and throw the result away (ADR-0084).
//!
//! On a PC the graphics driver compiles the programs of a model when they first run, which can take
//! longer than the transcription itself, and keeps them for the next time. macOS does the same for
//! Whisper. The app does that before the user waits for a transcript.

use std::path::Path;

use crate::error::Result;
use crate::helper::Program;
use crate::models::{TranscriptionEngine, WhisperModel};
use crate::stt::{WhisperStt, FILE_DECODING};

const SAMPLE_RATE: usize = 16_000;
const SECONDS: usize = 5;
/// Only for the log: nobody waits for these results.
const FAILED: &str = "first use";

/// Quiet noise. No voice detection runs before it, so the models work on all of it.
fn sound() -> Vec<f32> {
    let mut state = 1_u32;
    (0..SECONDS * SAMPLE_RATE)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state as f32 / u32::MAX as f32 - 0.5) * 0.02
        })
        .collect()
}

/// Whether ggml finds a graphics card, also one inside the processor. Without one nothing is compiled.
pub fn has_graphics_card() -> bool {
    use whisper_rs::whisper_rs_sys as sys;
    crate::ffi_guard::guard("graphics card", || {
        whisper_rs::install_logging_hooks();
        // SAFETY: the list of devices lives as long as the process, and the indices are inside it.
        unsafe {
            (0..sys::ggml_backend_dev_count())
                .map(|i| sys::ggml_backend_dev_type(sys::ggml_backend_dev_get(i)))
                .any(|kind| {
                    kind == sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_GPU
                        || kind == sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_IGPU
                })
        }
    })
    .unwrap_or(false)
}

/// `helper` is the `mojiroku-stt` program.
pub fn transcribe(model: &WhisperModel, model_path: &Path, helper: &Path) -> Result<()> {
    let sound = sound();
    match model.engine {
        TranscriptionEngine::Whisper => {
            WhisperStt::load(model_path, None)?.transcribe_with_decoding(
                &sound,
                Some("ja"),
                FILE_DECODING,
                None,
            )?;
        }
        TranscriptionEngine::Cohere => {
            let header = serde_json::json!({ "language": "ja", "samples": sound.len() });
            Program::start(helper, model_path, FAILED)?
                .ask::<serde_json::Value>(&header, &sound)?;
        }
    }
    Ok(())
}

/// For the Nemotron model, the only one for speakers that uses the graphics card.
pub fn tell_speakers_apart(model_path: &Path, helper: &Path) -> Result<()> {
    let sound = sound();
    let mut program = Program::start(helper, model_path, FAILED)?;
    program.ask::<serde_json::Value>(&serde_json::json!({ "samples": sound.len() }), &sound)?;
    program.ask::<serde_json::Value>(&serde_json::json!({ "samples": 0 }), &[])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_quiet_but_not_silent() {
        let sound = sound();
        assert_eq!(sound.len(), SECONDS * SAMPLE_RATE);
        assert!(sound.iter().all(|s| s.abs() <= 0.01));
        assert!(sound.iter().any(|s| s.abs() > 0.005));
    }

    #[cfg(not(any(target_os = "macos", feature = "vulkan")))]
    #[test]
    fn a_build_for_the_processor_finds_no_graphics_card() {
        assert!(!has_graphics_card());
    }

    /// The program is a shell script that answers like `mojiroku-stt`.
    #[cfg(unix)]
    #[test]
    fn the_speaker_model_gets_the_sound_and_its_end() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mojiroku-first-use-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("stt.sh");
        let bytes = SECONDS * SAMPLE_RATE * 4;
        let script = format!(
            "#!/bin/sh\necho '{{\"ready\":true}}'\nread -r first\nhead -c {bytes} > /dev/null\n\
             echo '{{}}'\nread -r last\nprintf '%s\\n%s\\n' \"$first\" \"$last\" > \"$1\"\n\
             echo '{{\"turns\":[]}}'\n"
        );
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let seen = dir.join("seen");
        tell_speakers_apart(&seen, &exe).unwrap();
        let seen = std::fs::read_to_string(&seen).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(seen, "{\"samples\":80000}\n{\"samples\":0}\n");
    }
}
