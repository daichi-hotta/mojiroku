//! Tell speakers apart with Nemotron 3 Diarization in the `mojiroku-stt` program (ADR-0067).
//!
//! The model follows up to eight speakers through the recording and says when each one speaks, also
//! at the same time. It makes no voiceprints, so TitaNet still makes the ones for names and the
//! speaker library (ADR-0018).

use std::collections::BTreeMap;
use std::path::Path;

use sherpa_onnx::{SpeakerEmbeddingExtractor, SpeakerEmbeddingExtractorConfig};

use super::{
    build_result, cmp_f32, embed_segment, l2_normalize, onnx_num_threads, valid_embedding,
    ClusterEmbeddings, DiarizationResult, Diarizer, Reassigned,
};
use crate::error::{CoreError, Result};
use crate::helper::Program;
use crate::lang::Lang;

const SAMPLE_RATE: u32 = 16_000;
/// How much audio goes to the program at once. It takes at most 10 minutes, and short pieces keep
/// the copies on the way there small.
const PIECE: usize = 60 * SAMPLE_RATE as usize;
/// A voiceprint comes from this much of a speaker's longest speech. More takes time and hardly
/// moves the average.
const VOICE_SECONDS: f32 = 60.0;
/// What the user sees when the program fails.
const FAILED: &str = "error.diarize.helper_failed";

pub struct NemotronDiarizer<'a> {
    /// The `mojiroku-stt` program.
    pub exe: &'a Path,
    pub model_path: &'a Path,
    /// TitaNet, as in [`super::SherpaDiarizer`].
    pub emb_model: &'a Path,
    pub lang: Lang,
}

/// `[start_ms, end_ms, speaker]` of each turn. Turns of different speakers may overlap.
#[derive(serde::Deserialize)]
struct Answer {
    turns: Vec<(u32, u32, i32)>,
}

impl Diarizer for NemotronDiarizer<'_> {
    fn diarize(&self, pcm: &[f32], sample_rate: u32) -> Result<DiarizationResult> {
        if sample_rate != SAMPLE_RATE {
            return Err(CoreError::Model(format!("{FAILED}: {sample_rate} Hz")));
        }
        let mut program = Program::start(self.exe, self.model_path, FAILED)?;
        for piece in pcm.chunks(PIECE) {
            let header = serde_json::json!({ "samples": piece.len() });
            program.ask::<serde_json::Value>(&header, piece)?;
        }
        let answer: Answer = program.ask(&serde_json::json!({ "samples": 0 }), &[])?;
        drop(program); // Frees its memory before TitaNet loads.
        let turns: Vec<Reassigned> = answer
            .turns
            .iter()
            .map(|&(start, end, label)| Reassigned {
                start: start as f32 / 1000.0,
                end: end as f32 / 1000.0,
                label,
            })
            .collect();
        if turns.is_empty() {
            return Ok(DiarizationResult::default());
        }
        let voices = crate::ffi_guard::guard("話者埋め込み (TitaNet)", || {
            voices(&turns, pcm, self.emb_model)
        })??;
        Ok(build_result(turns, voices, self.lang))
    }
}

/// One voiceprint per speaker, from the longest stretches in which nobody else speaks.
fn voices(turns: &[Reassigned], pcm: &[f32], emb_model: &Path) -> Result<ClusterEmbeddings> {
    let extractor = SpeakerEmbeddingExtractor::create(&SpeakerEmbeddingExtractorConfig {
        model: Some(emb_model.to_string_lossy().into_owned()),
        num_threads: onnx_num_threads(),
        ..Default::default()
    })
    .ok_or_else(|| CoreError::Model("埋め込み抽出器の構成に失敗".into()))?;
    let mut voices = BTreeMap::new();
    for (speaker, stretches) in voice_stretches(turns) {
        let mut sum = vec![0.0; extractor.dim() as usize];
        for (start, end) in stretches {
            crate::cancel::check()?;
            if let Some(voice) = embed_segment(&extractor, pcm, SAMPLE_RATE, start, end) {
                for (total, x) in sum.iter_mut().zip(&voice) {
                    *total += x * (end - start);
                }
            }
        }
        l2_normalize(&mut sum);
        if valid_embedding(&sum) {
            voices.insert(speaker, sum);
        }
    }
    Ok(voices)
}

/// The longest stretches of each speaker alone, up to [`VOICE_SECONDS`] in all. A speaker who is
/// never alone gets the whole turns.
fn voice_stretches(turns: &[Reassigned]) -> BTreeMap<i32, Vec<(f32, f32)>> {
    let mut stretches: BTreeMap<i32, Vec<(f32, f32)>> = BTreeMap::new();
    for turn in turns {
        let alone = stretches.entry(turn.label).or_default();
        let mut others: Vec<_> = turns
            .iter()
            .filter(|t| t.label != turn.label && t.start < turn.end && t.end > turn.start)
            .collect();
        others.sort_by(|a, b| cmp_f32(a.start, b.start));
        let mut from = turn.start;
        for other in others {
            if other.start > from {
                alone.push((from, other.start));
            }
            from = from.max(other.end);
        }
        if turn.end > from {
            alone.push((from, turn.end));
        }
    }
    for (speaker, list) in &mut stretches {
        if list.is_empty() {
            let own = turns.iter().filter(|t| t.label == *speaker);
            list.extend(own.map(|t| (t.start, t.end)));
        }
        list.sort_by(|a, b| cmp_f32(b.1 - b.0, a.1 - a.0));
        let mut total = 0.0;
        list.retain(|(start, end)| {
            let wanted = total < VOICE_SECONDS;
            total += end - start;
            wanted
        });
    }
    stretches
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(start: f32, end: f32, label: i32) -> Reassigned {
        Reassigned { start, end, label }
    }

    #[test]
    fn a_voiceprint_comes_from_the_longest_speech_of_one_speaker_alone() {
        let turns = [
            turn(0.0, 10.0, 1),
            turn(4.0, 6.0, 2),  // inside a turn of speaker 1
            turn(9.0, 12.0, 2), // begins before speaker 1 ends
            turn(20.0, 75.0, 1),
            turn(80.0, 90.0, 1),
        ];
        let stretches = voice_stretches(&turns);
        // 55 s, then one more to pass a minute; the short ones are not needed.
        assert_eq!(stretches[&1], [(20.0, 75.0), (80.0, 90.0)]);
        assert_eq!(stretches[&2], [(10.0, 12.0)]);
    }

    #[test]
    fn a_speaker_who_is_never_alone_keeps_the_whole_turns() {
        let turns = [turn(0.0, 10.0, 1), turn(2.0, 3.0, 2), turn(5.0, 7.0, 2)];
        assert_eq!(voice_stretches(&turns)[&2], [(5.0, 7.0), (2.0, 3.0)]);
    }
}
