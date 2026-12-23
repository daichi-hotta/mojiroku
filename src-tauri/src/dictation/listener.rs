//! Whisper for a dictation. It works through a long text while the user speaks, so that only the
//! last part is left at the release.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use mojiroku_core::error::{CoreError, Result};
use mojiroku_core::lang::Lang;
use mojiroku_core::models::{DEFAULT_VAD_MODEL, DEFAULT_WHISPER_MODEL};
use mojiroku_core::stt::{last_pause, SttEngine, WhisperStt};
use mojiroku_core::Transcript;

use super::WHISPER_RATE;
use crate::mic::MemoryReader;

/// How often to look for a pause.
const LOOK_AGAIN: Duration = Duration::from_millis(500);
/// Whisper understands a longer part better, and a shorter text is done quickly at the release.
const SHORTEST_PART: usize = 8 * WHISPER_RATE as usize;

pub(super) struct Listener {
    whisper: WhisperStt,
    vad_model: PathBuf,
    lang: Lang,
    /// The text of the first `heard` samples.
    transcript: Transcript,
    heard: usize,
}

impl Listener {
    pub(super) fn load(models_dir: &Path, terms: &[String], lang: Lang) -> Result<Self> {
        let vad_model = models_dir.join(DEFAULT_VAD_MODEL);
        let whisper = WhisperStt::load(
            models_dir.join(DEFAULT_WHISPER_MODEL),
            Some(vad_model.clone()),
        )?
        .for_dictation()
        .with_required_vad()
        .with_terms(terms);
        Ok(Self {
            whisper,
            vad_model,
            lang,
            transcript: Transcript::default(),
            heard: 0,
        })
    }

    /// Transcribes up to the last pause, again and again, until a message comes from `spoke`. If its
    /// other end is gone instead, nobody wants the text, and Whisper leaves the memory here.
    pub(super) fn listen(
        mut self,
        audio: &MemoryReader,
        spoke: &mpsc::Receiver<()>,
    ) -> Result<Self> {
        loop {
            match spoke.recv_timeout(LOOK_AGAIN) {
                Ok(()) => return Ok(self),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(CoreError::Cancelled),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let new = audio.read_from(self.heard, WHISPER_RATE);
            if new.len() < SHORTEST_PART {
                continue;
            }
            if let Some(cut) = last_pause(&self.vad_model, &new, SHORTEST_PART)? {
                self.transcribe(&new[..cut])?;
            }
        }
    }

    /// The text of the whole recording.
    pub(super) fn finish(mut self, recording: &[f32]) -> Result<Transcript> {
        self.transcribe(recording.get(self.heard..).unwrap_or_default())?;
        Ok(self.transcript)
    }

    fn transcribe(&mut self, part: &[f32]) -> Result<()> {
        if !part.is_empty() {
            let text = self.whisper.transcribe(part, Some(self.lang.code()))?;
            self.transcript.segments.extend(text.segments);
            self.heard += part.len();
        }
        Ok(())
    }
}
