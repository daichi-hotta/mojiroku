//! Whisper for a dictation. It works through a long text while the user speaks, so that only the
//! last part is left at the release.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use mojiroku_core::dictation::LineBreaks;
use mojiroku_core::error::{CoreError, Result};
use mojiroku_core::lang::Lang;
use mojiroku_core::models::{DEFAULT_VAD_MODEL, DEFAULT_WHISPER_MODEL};
use mojiroku_core::stt::{last_pause, WhisperStt};
use mojiroku_core::Transcript;

use super::WHISPER_RATE;
use crate::mic::MemoryReader;

/// How often to look for a pause at most.
const LOOK_AGAIN: Duration = Duration::from_millis(500);
/// Whisper understands a longer part better, and a shorter text is done quickly at the release.
const SHORTEST_PART: usize = 8 * WHISPER_RATE as usize;
/// `last_pause` always finds a place in a recording as long as this.
const LONGEST_PART: usize = 60 * WHISPER_RATE as usize;

pub(super) struct Listener {
    audio: MemoryReader,
    whisper: WhisperStt,
    vad_model: PathBuf,
    lang: Lang,
    breaks: LineBreaks,
    /// The text of the first `heard` samples.
    transcript: Transcript,
    heard: usize,
    /// The same samples, if the history wants them.
    kept: Option<Vec<f32>>,
}

impl Listener {
    pub(super) fn load(
        audio: MemoryReader,
        models_dir: &Path,
        terms: &[String],
        lang: Lang,
        breaks: LineBreaks,
        keeps_audio: bool,
    ) -> Result<Self> {
        let vad_model = models_dir.join(DEFAULT_VAD_MODEL);
        let whisper = WhisperStt::load(
            models_dir.join(DEFAULT_WHISPER_MODEL),
            Some(vad_model.clone()),
        )?
        .for_dictation()
        .with_required_vad()
        .with_terms(terms);
        Ok(Self {
            audio,
            whisper,
            vad_model,
            lang,
            breaks,
            transcript: Transcript::default(),
            heard: 0,
            kept: keeps_audio.then(Vec::new),
        })
    }

    /// Transcribes up to the last pause, again and again, until a message comes from `spoke`. If its
    /// other end is gone instead, nobody wants the text, and Whisper leaves the memory here.
    /// `transcribed` tells the display how far it is.
    pub(super) fn listen(
        mut self,
        spoke: &mpsc::Receiver<()>,
        transcribed: &AtomicUsize,
    ) -> Result<Self> {
        let mut wait = LOOK_AGAIN;
        let mut enough = SHORTEST_PART;
        loop {
            match spoke.recv_timeout(wait) {
                Ok(()) => return Ok(self),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(CoreError::Cancelled),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let new = self.audio.read_from(self.heard, WHISPER_RATE);
            if new.len() >= enough {
                // Without a pause the next look comes later and later, because each one reads all of it.
                enough = match self.transcribe_to_last_pause(&new) {
                    Ok(true) => SHORTEST_PART,
                    Ok(false) => (new.len() / 4 * 5).min(LONGEST_PART),
                    Err(error) => {
                        // `finish` tries this part once more.
                        eprintln!("dictation while the user speaks: {error}");
                        new.len() / 4 * 5
                    }
                };
                transcribed.store(self.heard, Ordering::Relaxed);
            }
            let missing = enough.saturating_sub(new.len()) as f64 / f64::from(WHISPER_RATE);
            wait = Duration::from_secs_f64(missing).max(LOOK_AGAIN);
        }
    }

    /// Whether there was a pause.
    fn transcribe_to_last_pause(&mut self, new: &[f32]) -> Result<bool> {
        let cut = last_pause(&self.vad_model, new, SHORTEST_PART)?;
        if let Some(cut) = cut {
            self.transcribe(&new[..cut])?;
        }
        Ok(cut.is_some())
    }

    /// The text of the whole recording, once the microphone is closed, and its audio.
    pub(super) fn finish(mut self) -> Result<(Transcript, Option<Vec<f32>>)> {
        let rest = self.audio.read_from(self.heard, WHISPER_RATE);
        self.transcribe(&rest)?;
        Ok((self.transcript, self.kept))
    }

    fn transcribe(&mut self, part: &[f32]) -> Result<()> {
        if !part.is_empty() {
            let lang = Some(self.lang.code());
            let mut text =
                (self.whisper).transcribe_to_pauses(part, lang, self.breaks.paragraphs)?;
            let before_ms = self.heard as u64 * 1000 / u64::from(WHISPER_RATE);
            for segment in &mut text.segments {
                segment.start_ms += before_ms;
                segment.end_ms += before_ms;
            }
            self.transcript.segments.extend(text.segments);
            self.heard += part.len();
            if let Some(kept) = &mut self.kept {
                kept.extend_from_slice(part);
            }
        }
        Ok(())
    }
}
