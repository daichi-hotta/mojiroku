//! Voice activity detection for silence removal.
//!
//! STT uses WhisperVadContext directly for Silero VAD (ADR-0008). Keep the unused Vad and
//! SpeechSpan abstractions for sharing speech spans with other stages.

use crate::error::Result;

/// Speech interval after removing silence.
#[derive(Debug, Clone, Copy)]
pub struct SpeechSpan {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// Voice activity detector interface.
pub trait Vad {
    /// Find speech in mono 16 kHz f32 PCM.
    fn detect(&self, pcm: &[f32], sample_rate: u32) -> Result<Vec<SpeechSpan>>;
}
