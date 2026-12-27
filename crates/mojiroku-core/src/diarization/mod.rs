//! Speaker diarization with sherpa-onnx and pyannote segmentation-3.0.
//!
//! Sherpa split three people into 8–13 clusters. Embed each turn with TitaNet, select anchors by
//! duration and reassign to the nearest anchor. Meeting A improved from 75% to 94% (ADR-0009).
//!
//! [`nemotron`] is the other way to find the speakers, a choice on trial (ADR-0067).

pub mod nemotron;

use std::collections::BTreeMap;
use std::path::PathBuf;

use sherpa_onnx::{
    FastClusteringConfig, OfflineSpeakerDiarization, OfflineSpeakerDiarizationConfig,
    OfflineSpeakerDiarizationSegment, OfflineSpeakerSegmentationModelConfig,
    OfflineSpeakerSegmentationPyannoteModelConfig, SpeakerEmbeddingExtractor,
    SpeakerEmbeddingExtractorConfig,
};

use crate::error::{CoreError, Result};
use crate::lang::{default_speaker_label, Lang};
use crate::schemas::Speaker;

/// Default clustering threshold from the ADR-0009 sweep.
pub const DEFAULT_THRESHOLD: f32 = 0.80;

/// Anchor duration must meet both absolute and relative thresholds.
const ANCHOR_MIN_SECONDS: f32 = 15.0;
const ANCHOR_MIN_FRACTION: f32 = 0.06;
// Duration seeds stable groups; shorter distinct voices are retained below.
// A merge needs positive voice evidence, not merely a nearest available group.
const MIN_MERGE_COSINE: f32 = 0.65;
// A weak match is not enough evidence to create another speaker. Require both
// sustained speech and clear separation from the existing group centroids.
const NEW_SPEAKER_MIN_SECONDS: f32 = 1.0;
const NEW_SPEAKER_MAX_COSINE: f32 = 0.40;
// Embeddings of short turns are noisy: in a 32-minute one-on-one, the dominant
// speaker's own sub-2 s turns scored a median cosine of 0.40 against that speaker's
// centroid. A candidate made only of such turns must be less similar to an anchor
// than the anchor's own short turns usually are (ADR-0042).
const SHORT_TURN_SECONDS: f32 = 2.0;
const SHORT_TURN_MIN_SAMPLES: usize = 10;
const SHORT_TURN_PERCENTILE: f32 = 0.05;

/// Expand shorter turns to this window before embedding.
const EMBED_MIN_SECONDS: f32 = 0.3;

/// TitaNet throws a C++ mask broadcast error above 12,288 feature frames (122.88 s). Tests passed
/// at 122 s and failed at 123 s. Use the middle 120 s of long turns.
const EMBED_MAX_SECONDS: f32 = 120.0;

/// Cap ONNX intra-op threads. On a 4P+4E machine, six minutes took 166 s with one thread and 69 s
/// with four, with identical output. Eight took 98 s. Heavy jobs already run serially.
const ONNX_MAX_THREADS: usize = 4;

/// Limit threads to logical cores and ONNX_MAX_THREADS.
fn onnx_num_threads() -> i32 {
    std::thread::available_parallelism()
        .map(|n| n.get().min(ONNX_MAX_THREADS))
        .unwrap_or(1) as i32
}

/// Speaker and time interval.
#[derive(Debug, Clone)]
pub struct SpeakerTurn {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker_id: String,
}

/// L2-normalized centroid for matching across meetings (ADR-0018).
#[derive(Debug, Clone)]
pub struct SpeakerEmbedding {
    pub speaker_id: String,
    pub vector: Vec<f32>,
    /// Total speech in ms for the enrollment gate. Short clips give unstable matches.
    pub duration_ms: u64,
}

/// Diarization result.
#[derive(Debug, Clone, Default)]
pub struct DiarizationResult {
    pub speakers: Vec<Speaker>,
    pub turns: Vec<SpeakerTurn>,
    /// Library voiceprints keyed by speaker IDs (S1 onward, ADR-0018).
    pub embeddings: Vec<SpeakerEmbedding>,
}

/// Use a conservative cosine threshold to transfer names and corrections on the same recording.
/// Avoid assigning a name to another person (ADR-0024).
pub const CARRY_DISPLAY_NAME_MIN_COS: f32 = 0.5;

/// Try to preserve display names after rerunning diarization (ADR-0024).
pub fn carry_display_names(
    old: &[(Speaker, Vec<f32>)],
    new: &[(Speaker, Vec<f32>)],
    min_cos: f32,
) -> Vec<(String, Option<String>)> {
    let mut carried: Vec<Option<String>> = vec![None; new.len()];
    for (oi, ni) in match_voices(old, new, min_cos) {
        carried[ni] = old[oi].0.display_name.clone();
    }
    new.iter()
        .enumerate()
        .map(|(ni, (sp, _))| (sp.id.clone(), carried[ni].take()))
        .collect()
}

/// Greedily match by descending cosine and return old/new index pairs.
///
/// Normalized vectors make dot products equal cosine. Skip mismatched dimensions.
pub(crate) fn match_voices<O, N>(
    old: &[(O, Vec<f32>)],
    new: &[(N, Vec<f32>)],
    min_cos: f32,
) -> Vec<(usize, usize)> {
    // Rank all pairs and match one to one.
    let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
    for (oi, (_, ov)) in old.iter().enumerate() {
        for (ni, (_, nv)) in new.iter().enumerate() {
            if ov.len() != nv.len() || ov.is_empty() {
                continue;
            }
            let cos: f32 = ov.iter().zip(nv).map(|(a, b)| a * b).sum();
            if cos >= min_cos {
                pairs.push((cos, oi, ni));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut old_used = vec![false; old.len()];
    let mut new_used = vec![false; new.len()];
    let mut matched = Vec::new();
    for (_, oi, ni) in pairs {
        if old_used[oi] || new_used[ni] {
            continue;
        }
        old_used[oi] = true;
        new_used[ni] = true;
        matched.push((oi, ni));
    }
    matched
}

/// Speaker diarization interface.
pub trait Diarizer {
    /// Pass the original 16 kHz mono audio before VAD so timestamps stay aligned.
    fn diarize(&self, pcm: &[f32], sample_rate: u32) -> Result<DiarizationResult>;
}

/// Sherpa diarizer holding model paths and a threshold.
pub struct SherpaDiarizer {
    seg_model: PathBuf,
    emb_model: PathBuf,
    threshold: f32,
    /// How many clusters to make. `None` lets the threshold decide.
    num_speakers: Option<u16>,
    /// Language for default speaker labels saved in the database.
    lang: Lang,
}

impl SherpaDiarizer {
    /// Paths for pyannote segmentation and TitaNet embeddings.
    pub fn new(
        seg_model: impl Into<PathBuf>,
        emb_model: impl Into<PathBuf>,
        threshold: f32,
        lang: Lang,
    ) -> Self {
        Self {
            seg_model: seg_model.into(),
            emb_model: emb_model.into(),
            threshold,
            num_speakers: None,
            lang,
        }
    }

    /// Make this many clusters instead of using the threshold. The consolidation can still join them.
    pub fn with_num_speakers(mut self, num_speakers: Option<u16>) -> Self {
        self.num_speakers = num_speakers;
        self
    }

    fn config(&self) -> OfflineSpeakerDiarizationConfig {
        OfflineSpeakerDiarizationConfig {
            segmentation: OfflineSpeakerSegmentationModelConfig {
                pyannote: OfflineSpeakerSegmentationPyannoteModelConfig {
                    model: Some(self.seg_model.to_string_lossy().into_owned()),
                },
                num_threads: onnx_num_threads(),
                ..Default::default()
            },
            embedding: SpeakerEmbeddingExtractorConfig {
                model: Some(self.emb_model.to_string_lossy().into_owned()),
                num_threads: onnx_num_threads(),
                ..Default::default()
            },
            clustering: FastClusteringConfig {
                // Without a number the threshold decides (ADR-0009).
                num_clusters: self.num_speakers.map_or(-1, i32::from),
                threshold: self.threshold,
            },
            min_duration_on: 0.3,
            min_duration_off: 0.5,
        }
    }
}

impl Diarizer for SherpaDiarizer {
    fn diarize(&self, pcm: &[f32], sample_rate: u32) -> Result<DiarizationResult> {
        // Catch ONNX C++ exceptions such as bad_alloc at the FFI boundary.
        crate::ffi_guard::guard("話者分離 (sherpa-onnx)", || {
            self.diarize_inner(pcm, sample_rate)
        })?
    }
}

impl SherpaDiarizer {
    fn diarize_inner(&self, pcm: &[f32], sample_rate: u32) -> Result<DiarizationResult> {
        let sd = OfflineSpeakerDiarization::create(&self.config())
            .ok_or_else(|| CoreError::Model("diarization の構成に失敗".into()))?;
        if sd.sample_rate() as u32 != sample_rate {
            return Err(CoreError::Model(format!(
                "diarization は {}Hz を要求（入力 {}Hz）。原音声を 16k mono で渡すこと",
                sd.sample_rate(),
                sample_rate
            )));
        }
        let t_proc = std::time::Instant::now();
        let result = sd
            .process(pcm)
            .ok_or_else(|| CoreError::Model("diarization 推論に失敗".into()))?;
        let raw = result.sort_by_start_time();
        let proc_s = t_proc.elapsed().as_secs_f32();
        // Release both ONNX sessions before consolidation creates another extractor. Three
        // concurrent sessions risk bad_alloc on 16 GB machines.
        drop(result);
        drop(sd);
        if raw.is_empty() {
            return Ok(DiarizationResult::default());
        }
        // Dump raw boundaries for Issue #65.
        if let Some(path) = std::env::var_os("MOJIROKU_DEBUG_TURNS") {
            let rows: Vec<_> = raw
                .iter()
                .map(|s| serde_json::json!({"start": s.start, "end": s.end, "speaker": s.speaker}))
                .collect();
            let mut raw_path = std::path::PathBuf::from(path);
            raw_path.set_extension("raw.json");
            let _ = std::fs::write(
                raw_path,
                serde_json::to_vec_pretty(&rows).unwrap_or_default(),
            );
        }

        let t_cons = std::time::Instant::now();
        let (turns, centroids) = consolidate(&raw, pcm, sample_rate, &self.emb_model)?;
        let cons_s = t_cons.elapsed().as_secs_f32();
        // Set MOJIROKU_DIAR_TIMING=1 to profile long recordings.
        if std::env::var_os("MOJIROKU_DIAR_TIMING").is_some() {
            eprintln!(
                "[diar-timing] audio={:.1}s raw_segments={} sherpa_process={:.1}s consolidate={:.1}s",
                pcm.len() as f32 / sample_rate as f32,
                raw.len(),
                proc_s,
                cons_s
            );
        }
        Ok(build_result(turns, centroids, self.lang))
    }
}

/// Consolidated turn in seconds with its reassigned cluster.
struct Reassigned {
    start: f32,
    end: f32,
    label: i32,
}

/// Cluster ID to normalized voiceprint centroid.
type ClusterEmbeddings = BTreeMap<i32, Vec<f32>>;

/// Combine fragments using duration anchors and nearest centroids (strategy A).
fn consolidate(
    raw: &[OfflineSpeakerDiarizationSegment],
    pcm: &[f32],
    sr: u32,
    emb_model: &std::path::Path,
) -> Result<(Vec<Reassigned>, ClusterEmbeddings)> {
    let extractor = SpeakerEmbeddingExtractor::create(&SpeakerEmbeddingExtractorConfig {
        model: Some(emb_model.to_string_lossy().into_owned()),
        num_threads: onnx_num_threads(),
        ..Default::default()
    })
    .ok_or_else(|| CoreError::Model("埋め込み抽出器の構成に失敗".into()))?;
    let dim = extractor.dim() as usize;

    // Per-turn embeddings. Short or failed turns may have none.
    let embs: Vec<Option<Vec<f32>>> = raw
        .iter()
        .map(|s| embed_segment(&extractor, pcm, sr, s.start, s.end))
        .collect();

    // Accumulate duration-weighted centroids and total speech per cluster.
    let mut dur: BTreeMap<i32, f32> = BTreeMap::new();
    let mut acc: BTreeMap<i32, Vec<f32>> = BTreeMap::new();
    for (s, e) in raw.iter().zip(embs.iter()) {
        let w = s.end - s.start;
        *dur.entry(s.speaker).or_insert(0.0) += w;
        if let Some(emb) = e {
            let v = acc.entry(s.speaker).or_insert_with(|| vec![0.0; dim]);
            for (a, x) in v.iter_mut().zip(emb.iter()) {
                *a += x * w;
            }
        }
    }
    let mut centroid: BTreeMap<i32, Vec<f32>> = BTreeMap::new();
    for (c, mut v) in acc {
        l2_normalize(&mut v);
        if valid_embedding(&v) {
            centroid.insert(c, v);
        }
    }

    // Rank clusters with centroids that meet both duration thresholds.
    let evidence = ShortTurnEvidence::measure(raw, &embs, &centroid, &dur);
    let anchors = select_supported_anchors(&centroid, &dur, &evidence);

    if anchors.is_empty() {
        // If all embeddings fail under memory pressure, return no speakers. This preserves the
        // transcript without labels. Indexing anchors[0] would panic and lose the whole job
        // (ADR-0021).
        return Ok((Vec::new(), BTreeMap::new()));
    }

    // Reassign each turn to its nearest anchor.

    let out: Vec<Reassigned> = raw
        .iter()
        .zip(embs.iter())
        .map(|(s, e)| {
            let label = match e {
                // Use the turn's own embedding when available.
                Some(emb) => supported_assignment(emb, s.speaker, &anchors, &centroid),
                // Otherwise use its cluster centroid or the longest anchor.
                None => centroid
                    .get(&s.speaker)
                    .map(|c| supported_assignment(c, s.speaker, &anchors, &centroid))
                    .unwrap_or(s.speaker),
            };
            Reassigned {
                start: s.start,
                end: s.end,
                label,
            }
        })
        .collect();

    // Recompute duration-weighted voiceprints after reassignment (ADR-0018).
    let mut emb_acc: BTreeMap<i32, Vec<f32>> = BTreeMap::new();
    for (r, e) in out.iter().zip(embs.iter()) {
        if let Some(emb) = e {
            let w = r.end - r.start;
            let v = emb_acc.entry(r.label).or_insert_with(|| vec![0.0; dim]);
            for (a, x) in v.iter_mut().zip(emb.iter()) {
                *a += x * w;
            }
        }
    }
    let speaker_centroids: BTreeMap<i32, Vec<f32>> = emb_acc
        .into_iter()
        .map(|(c, mut v)| {
            l2_normalize(&mut v);
            (c, v)
        })
        .collect();
    Ok((out, speaker_centroids))
}

/// Select clusters with enough speech and a centroid, longest first.
fn select_anchors(centroid: &BTreeMap<i32, Vec<f32>>, dur: &BTreeMap<i32, f32>) -> Vec<i32> {
    let total: f32 = dur.values().sum();
    let floor = (ANCHOR_MIN_FRACTION * total).max(ANCHOR_MIN_SECONDS);
    let mut anchors: Vec<i32> = centroid
        .keys()
        .copied()
        .filter(|c| dur.get(c).copied().unwrap_or(0.0) >= floor)
        .collect();
    if anchors.is_empty() {
        // For very short meetings, fall back to the longest cluster with a centroid.
        if let Some(&c) = centroid.keys().max_by(|a, b| cmp_f32(dur[a], dur[b])) {
            anchors.push(c);
        }
    }
    anchors.sort_by(|a, b| cmp_f32(dur[b], dur[a]));
    anchors
}

/// What the short turns of a recording say about voice similarity.
#[derive(Default)]
struct ShortTurnEvidence {
    /// Longest raw turn of each cluster, in seconds.
    longest: BTreeMap<i32, f32>,
    /// Per duration anchor: the cosine below which only a small share of that
    /// anchor's own short turns fall. Present only with enough short turns.
    own_short_turn_floor: BTreeMap<i32, f32>,
}

impl ShortTurnEvidence {
    fn measure(
        raw: &[OfflineSpeakerDiarizationSegment],
        embs: &[Option<Vec<f32>>],
        centroid: &ClusterEmbeddings,
        dur: &BTreeMap<i32, f32>,
    ) -> Self {
        let mut longest: BTreeMap<i32, f32> = BTreeMap::new();
        for s in raw {
            let d = longest.entry(s.speaker).or_insert(0.0);
            *d = d.max(s.end - s.start);
        }
        let mut own_short_turn_floor = BTreeMap::new();
        for anchor in select_anchors(centroid, dur) {
            let voice = &centroid[&anchor];
            let mut scores: Vec<f32> = raw
                .iter()
                .zip(embs)
                .filter(|(s, _)| s.speaker == anchor && s.end - s.start < SHORT_TURN_SECONDS)
                .filter_map(|(_, e)| e.as_ref().map(|e| dot(e, voice)))
                .filter(|score| score.is_finite())
                .collect();
            if let Some(floor) = low_percentile(&mut scores) {
                own_short_turn_floor.insert(anchor, floor);
            }
        }
        Self {
            longest,
            own_short_turn_floor,
        }
    }

    /// Sub-second windows carry little voice identity, however many of them a cluster
    /// accumulates. A cluster without a longest turn on record is not restricted.
    fn has_turn_of(&self, candidate: i32, seconds: f32) -> bool {
        self.longest.get(&candidate).is_none_or(|d| *d >= seconds)
    }

    /// Highest cosine to `anchor` at which `candidate` still counts as a different voice.
    fn max_cosine(&self, candidate: i32, anchor: i32) -> f32 {
        let only_short_turns = self
            .longest
            .get(&candidate)
            .is_some_and(|d| *d < SHORT_TURN_SECONDS);
        match self.own_short_turn_floor.get(&anchor) {
            Some(floor) if only_short_turns => floor.min(NEW_SPEAKER_MAX_COSINE),
            _ => NEW_SPEAKER_MAX_COSINE,
        }
    }
}

/// `SHORT_TURN_PERCENTILE` of `scores`, or `None` below `SHORT_TURN_MIN_SAMPLES`.
fn low_percentile(scores: &mut [f32]) -> Option<f32> {
    if scores.len() < SHORT_TURN_MIN_SAMPLES {
        return None;
    }
    scores.sort_by(|a, b| cmp_f32(*a, *b));
    let i = ((scores.len() - 1) as f32 * SHORT_TURN_PERCENTILE).floor() as usize;
    Some(scores[i])
}

/// Retain short clusters whose voices are not sufficiently similar to an existing anchor.
/// Original long-duration groups remain anchor candidates.
fn select_supported_anchors(
    centroid: &ClusterEmbeddings,
    dur: &BTreeMap<i32, f32>,
    evidence: &ShortTurnEvidence,
) -> Vec<i32> {
    let mut anchors: Vec<_> = select_anchors(centroid, dur)
        .into_iter()
        .filter(|id| valid_embedding(&centroid[id]))
        .collect();
    let mut candidates: Vec<_> = centroid
        .iter()
        .filter(|(_, v)| valid_embedding(v))
        .map(|(id, _)| *id)
        .collect();
    candidates.sort_by(|a, b| cmp_f32(dur[b], dur[a]).then(a.cmp(b)));
    for candidate in candidates {
        if !anchors.contains(&candidate)
            && dur[&candidate] >= NEW_SPEAKER_MIN_SECONDS
            && evidence.has_turn_of(candidate, NEW_SPEAKER_MIN_SECONDS)
            && !anchors.iter().any(|anchor| {
                dot(&centroid[&candidate], &centroid[anchor])
                    >= evidence.max_cosine(candidate, *anchor)
            })
        {
            anchors.push(candidate);
        }
    }
    anchors
}

fn supported_assignment(
    emb: &[f32],
    original: i32,
    anchors: &[i32],
    centroids: &ClusterEmbeddings,
) -> i32 {
    nearest_anchor(emb, anchors, centroids)
        .filter(|nearest| dot(emb, &centroids[nearest]) >= MIN_MERGE_COSINE)
        // Short or noisy utterances must not resurrect discarded raw labels.
        // Their aggregate cluster voice is more stable than one weak embedding.
        .or_else(|| {
            centroids
                .get(&original)
                .and_then(|voice| nearest_anchor(voice, anchors, centroids))
        })
        .unwrap_or(original)
}

/// Find the nearest anchor by cosine using normalized dot products.
fn nearest_anchor(emb: &[f32], anchors: &[i32], centroid: &BTreeMap<i32, Vec<f32>>) -> Option<i32> {
    anchors
        .iter()
        .filter_map(|c| centroid.get(c).map(|v| (*c, dot(emb, v))))
        .filter(|(_, score)| score.is_finite())
        .max_by(|a, b| cmp_f32(a.1, b.1))
        .map(|(c, _)| c)
}

/// Extract a normalized TitaNet embedding, expanding short windows around the center.
fn embed_segment(
    ext: &SpeakerEmbeddingExtractor,
    pcm: &[f32],
    sr: u32,
    start_s: f32,
    end_s: f32,
) -> Option<Vec<f32>> {
    let (a, b) = embed_window(start_s, end_s, sr, pcm.len())?;
    // Confine C++ failures to this turn by returning None.
    let emb = crate::ffi_guard::guard("話者埋め込み (TitaNet)", || {
        let stream = ext.create_stream()?;
        stream.accept_waveform(sr as i32, &pcm[a..b]);
        stream.input_finished();
        if !ext.is_ready(&stream) {
            return None;
        }
        ext.compute(&stream)
    })
    .ok()
    .flatten();
    let mut emb = emb?;
    l2_normalize(&mut emb);
    valid_embedding(&emb).then_some(emb)
}

/// Compute a bounded PCM interval [a, b) for embedding.
fn embed_window(start_s: f32, end_s: f32, sr: u32, n: usize) -> Option<(usize, usize)> {
    let n = n as isize;
    let srf = sr as f32;
    let mut a = (start_s * srf) as isize;
    let mut b = (end_s * srf) as isize;
    let min_len = (EMBED_MIN_SECONDS * srf) as isize;
    let max_len = (EMBED_MAX_SECONDS * srf) as isize;
    if b - a < min_len {
        let center = (a + b) / 2;
        a = center - min_len / 2;
        b = a + min_len;
    } else if b - a > max_len {
        let center = (a + b) / 2;
        a = center - max_len / 2;
        b = a + max_len;
    }
    let a = a.clamp(0, n) as usize;
    let b = b.clamp(0, n) as usize;
    (b > a).then_some((a, b))
}

fn l2_normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

fn valid_embedding(vector: &[f32]) -> bool {
    !vector.is_empty() && vector.iter().all(|v| v.is_finite()) && vector.iter().any(|v| *v != 0.0)
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Compare finite durations, similarities and times. NaN is unexpected.
fn cmp_f32(a: f32, b: f32) -> std::cmp::Ordering {
    a.partial_cmp(&b)
        .expect("finite f32 in diarization ordering")
}

/// Build the result from reassigned turns, numbering anchors by duration.
fn build_result(
    mut turns: Vec<Reassigned>,
    centroids: BTreeMap<i32, Vec<f32>>,
    lang: Lang,
) -> DiarizationResult {
    // Assign S1 to the longest speaker after reassignment.
    let mut dur: BTreeMap<i32, f32> = BTreeMap::new();
    for t in &turns {
        *dur.entry(t.label).or_insert(0.0) += t.end - t.start;
    }
    let mut order: Vec<i32> = dur.keys().copied().collect();
    order.sort_by(|a, b| cmp_f32(dur[b], dur[a]));
    let id_of: BTreeMap<i32, String> = order
        .iter()
        .enumerate()
        .map(|(i, c)| (*c, format!("S{}", i + 1)))
        .collect();

    let speakers: Vec<Speaker> = order
        .iter()
        .enumerate()
        .map(|(i, c)| Speaker {
            id: id_of[c].clone(),
            label: default_speaker_label(i + 1, lang),
            display_name: None,
        })
        .collect();

    // Map voiceprints to speaker IDs and skip missing centroids (ADR-0018).
    let embeddings: Vec<SpeakerEmbedding> = order
        .iter()
        .filter_map(|c| {
            centroids.get(c).map(|v| SpeakerEmbedding {
                speaker_id: id_of[c].clone(),
                vector: v.clone(),
                duration_ms: (dur[c] * 1000.0).round() as u64,
            })
        })
        .collect();

    // Sort by time and merge adjacent turns by the same speaker.
    turns.sort_by(|a, b| cmp_f32(a.start, b.start));
    let mut merged: Vec<SpeakerTurn> = Vec::new();
    for t in turns {
        let sid = id_of[&t.label].clone();
        let start_ms = (t.start * 1000.0).round() as u64;
        let end_ms = (t.end * 1000.0).round() as u64;
        if let Some(last) = merged.last_mut() {
            if last.speaker_id == sid && start_ms <= last.end_ms + 200 {
                last.end_ms = end_ms.max(last.end_ms);
                continue;
            }
        }
        merged.push(SpeakerTurn {
            start_ms,
            end_ms,
            speaker_id: sid,
        });
    }

    DiarizationResult {
        speakers,
        turns: merged,
        embeddings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spk(id: &str, name: Option<&str>) -> Speaker {
        Speaker {
            id: id.into(),
            label: format!("話者{id}"),
            display_name: name.map(Into::into),
        }
    }

    #[test]
    fn carry_display_names_matches_by_voiceprint() {
        // Reverse the two voiceprints. Only S1 has a name (Tanaka).
        let old = vec![
            (spk("S1", Some("田中")), vec![1.0, 0.0]),
            (spk("S2", None), vec![0.0, 1.0]),
        ];
        let new = vec![
            (spk("N1", None), vec![0.0, 1.0]),
            (spk("N2", None), vec![1.0, 0.0]),
        ];
        let out = carry_display_names(&old, &new, 0.7);
        let n1 = out.iter().find(|(id, _)| id == "N1").unwrap();
        let n2 = out.iter().find(|(id, _)| id == "N2").unwrap();
        assert_eq!(n2.1.as_deref(), Some("田中")); // Carry the name by voiceprint
        assert!(n1.1.is_none()); // S2 was unnamed
    }

    #[test]
    fn carry_display_names_drops_below_threshold_and_handles_count_change() {
        // Only one of two new speakers meets Tanaka's cosine threshold.
        let old = vec![(spk("S1", Some("田中")), vec![1.0, 0.0])];
        let new = vec![
            (spk("N1", None), vec![0.99, 0.14]),
            (spk("N2", None), vec![0.0, 1.0]),
        ];
        let out = carry_display_names(&old, &new, 0.9);
        assert_eq!(out.len(), 2);
        assert_eq!(
            out.iter().find(|(id, _)| id == "N1").unwrap().1.as_deref(),
            Some("田中")
        );
        assert!(out.iter().find(|(id, _)| id == "N2").unwrap().1.is_none());
        // Empty input yields empty output.
        assert!(carry_display_names(&[], &[], 0.5).is_empty());
    }

    #[test]
    fn a_known_number_of_speakers_replaces_the_threshold() {
        let clusters = |n| {
            SherpaDiarizer::new("seg", "emb", DEFAULT_THRESHOLD, Lang::Ja)
                .with_num_speakers(n)
                .config()
                .clustering
                .num_clusters
        };
        assert_eq!(clusters(None), -1);
        assert_eq!(clusters(Some(3)), 3);
    }

    #[test]
    fn build_result_exposes_per_speaker_embeddings() {
        // Map both anchor centroids to the correct speaker IDs.
        let turns = vec![
            Reassigned {
                start: 0.0,
                end: 10.0,
                label: 0,
            },
            Reassigned {
                start: 10.0,
                end: 14.0,
                label: 1,
            },
        ];
        let mut centroids = BTreeMap::new();
        centroids.insert(0, vec![1.0, 0.0]);
        centroids.insert(1, vec![0.0, 1.0]);

        let r = build_result(turns, centroids, Lang::Ja);

        // Anchor 0 spoke longest and becomes S1.
        assert_eq!(r.speakers[0].id, "S1");
        assert_eq!(r.speakers[0].label, "話者1");
        assert_eq!(r.embeddings.len(), 2);
        let s1 = r.embeddings.iter().find(|e| e.speaker_id == "S1").unwrap();
        assert_eq!(s1.vector, vec![1.0, 0.0]);
        assert_eq!(s1.duration_ms, 10_000); // anchor 0 = 10s
        let s2 = r.embeddings.iter().find(|e| e.speaker_id == "S2").unwrap();
        assert_eq!(s2.vector, vec![0.0, 1.0]);
        assert_eq!(s2.duration_ms, 4_000); // anchor 1 = 4s
    }

    /// English Speaker N labels match speakerLabelFromId.
    #[test]
    fn build_result_labels_follow_lang() {
        let turns = vec![
            Reassigned {
                start: 0.0,
                end: 10.0,
                label: 0,
            },
            Reassigned {
                start: 10.0,
                end: 14.0,
                label: 1,
            },
        ];
        let r = build_result(turns, BTreeMap::new(), Lang::En);
        assert_eq!(r.speakers[0].label, "Speaker 1");
        assert_eq!(r.speakers[1].label, "Speaker 2");
    }

    /// All embeddings failed, so no anchor is available.
    #[test]
    fn select_anchors_empty_when_no_centroids() {
        let centroid: BTreeMap<i32, Vec<f32>> = BTreeMap::new();
        let mut dur: BTreeMap<i32, f32> = BTreeMap::new();
        dur.insert(0, 42.0); // Duration but no centroid
        dur.insert(1, 8.0);
        assert!(select_anchors(&centroid, &dur).is_empty());
    }

    /// Below the floor, use the longest cluster with a centroid.
    #[test]
    fn select_anchors_falls_back_to_largest_when_all_below_floor() {
        let mut centroid: BTreeMap<i32, Vec<f32>> = BTreeMap::new();
        centroid.insert(0, vec![1.0, 0.0]);
        centroid.insert(1, vec![0.0, 1.0]);
        let mut dur: BTreeMap<i32, f32> = BTreeMap::new();
        dur.insert(0, 1.0); // Both under 15 seconds
        dur.insert(1, 3.0);
        assert_eq!(select_anchors(&centroid, &dur), vec![1]); // Only cluster 1 survives
    }

    #[test]
    fn invalid_short_centroids_do_not_poison_valid_anchors() {
        let voices = BTreeMap::from([
            (0, vec![1.0, 0.0]),
            (1, vec![f32::NAN, 0.0]),
            (2, vec![0.0, 0.0]),
        ]);
        let durations = BTreeMap::from([(0, 60.0), (1, 1.0), (2, 1.0)]);
        let anchors = select_supported_anchors(&voices, &durations, &ShortTurnEvidence::default());
        assert_eq!(anchors, vec![0]);
        assert_eq!(supported_assignment(&[1.0, 0.0], 0, &anchors, &voices), 0);
        assert_eq!(nearest_anchor(&[1.0, 0.0], &[0, 1], &voices), Some(0));
    }

    #[test]
    fn short_distinct_voices_survive_duration_cleanup() {
        let voices = BTreeMap::from([(0, vec![1.0, 0.0]), (1, vec![0.0, 1.0])]);
        for durations in [
            BTreeMap::from([(0, 60.0), (1, 10.0)]),
            BTreeMap::from([(0, 600.0), (1, 30.0)]),
            BTreeMap::from([(0, 3.0), (1, 1.0)]),
        ] {
            let anchors =
                select_supported_anchors(&voices, &durations, &ShortTurnEvidence::default());
            assert_eq!(anchors.len(), 2);
            assert_eq!(supported_assignment(&voices[&1], 1, &anchors, &voices), 1);
        }
    }

    #[test]
    fn short_voice_variations_do_not_create_extra_speakers() {
        let voices = BTreeMap::from([
            (0, vec![1.0, 0.0, 0.0]),
            (1, vec![0.48, 0.8772685, 0.0]),
            (2, vec![0.43, 0.0, 0.9028289]),
            (3, vec![0.2, 0.0, -0.9797959]),
        ]);
        let durations = BTreeMap::from([(0, 60.0), (1, 2.4), (2, 1.7), (3, 0.6)]);
        let anchors = select_supported_anchors(&voices, &durations, &ShortTurnEvidence::default());
        assert_eq!(anchors, vec![0]);
        for (id, voice) in &voices {
            assert_eq!(supported_assignment(voice, *id, &anchors, &voices), 0);
        }
    }

    #[test]
    fn clearly_distinct_brief_voice_survives_without_splitting_established_voice() {
        let voices = BTreeMap::from([
            (0, vec![1.0, 0.0, 0.0]),
            (1, vec![0.48, 0.8772685, 0.0]),
            (2, vec![0.0, 0.0, 1.0]),
        ]);
        let durations = BTreeMap::from([(0, 60.0), (1, 2.4), (2, 2.5)]);
        let anchors = select_supported_anchors(&voices, &durations, &ShortTurnEvidence::default());
        assert_eq!(anchors, vec![0, 2]);
        assert_eq!(supported_assignment(&voices[&1], 1, &anchors, &voices), 0);
        assert_eq!(supported_assignment(&voices[&2], 2, &anchors, &voices), 2);
    }

    /// Anchor 0's own short turns sometimes score as low as 0.1 against its centroid,
    /// so a candidate made of short turns at 0.2 is not evidence of another voice.
    fn one_on_one_evidence(candidate_longest: f32) -> ShortTurnEvidence {
        ShortTurnEvidence {
            longest: BTreeMap::from([(0, 40.0), (1, candidate_longest)]),
            own_short_turn_floor: BTreeMap::from([(0, 0.1)]),
        }
    }

    #[test]
    fn short_turn_fragments_merge_when_the_anchor_itself_scores_that_low() {
        let voices = BTreeMap::from([(0, vec![1.0, 0.0]), (1, vec![0.2, 0.9797959])]);
        let durations = BTreeMap::from([(0, 900.0), (1, 2.5)]);
        let anchors = select_supported_anchors(&voices, &durations, &one_on_one_evidence(1.9));
        assert_eq!(anchors, vec![0]);
        assert_eq!(supported_assignment(&voices[&1], 1, &anchors, &voices), 0);
    }

    #[test]
    fn candidate_with_a_long_turn_keeps_the_fixed_threshold() {
        let voices = BTreeMap::from([(0, vec![1.0, 0.0]), (1, vec![0.2, 0.9797959])]);
        let durations = BTreeMap::from([(0, 900.0), (1, 2.5)]);
        let anchors = select_supported_anchors(&voices, &durations, &one_on_one_evidence(2.5));
        assert_eq!(anchors, vec![0, 1]);
    }

    #[test]
    fn short_candidate_clearly_below_the_anchor_floor_survives() {
        let voices = BTreeMap::from([(0, vec![1.0, 0.0]), (1, vec![0.05, 0.998_749_2])]);
        let durations = BTreeMap::from([(0, 900.0), (1, 1.3)]);
        let anchors = select_supported_anchors(&voices, &durations, &one_on_one_evidence(1.3));
        assert_eq!(anchors, vec![0, 1]);
    }

    #[test]
    fn accumulated_subsecond_turns_do_not_create_a_speaker() {
        let voices = BTreeMap::from([(0, vec![1.0, 0.0]), (1, vec![0.0, 1.0])]);
        let durations = BTreeMap::from([(0, 900.0), (1, 1.6)]);
        let anchors = select_supported_anchors(&voices, &durations, &one_on_one_evidence(0.5));
        assert_eq!(anchors, vec![0]);
    }

    #[test]
    fn few_short_turns_do_not_set_a_floor() {
        let mut scores = vec![0.1; SHORT_TURN_MIN_SAMPLES - 1];
        assert_eq!(low_percentile(&mut scores), None);
        let mut scores: Vec<f32> = (0..21).map(|i| i as f32 / 20.0).collect();
        scores.reverse();
        assert_eq!(low_percentile(&mut scores), Some(0.05));
    }

    #[test]
    fn weak_turn_does_not_resurrect_a_merged_fragment() {
        let voices = BTreeMap::from([(0, vec![1.0, 0.0]), (1, vec![0.8, 0.6])]);
        let durations = BTreeMap::from([(0, 60.0), (1, 2.0)]);
        let anchors = select_supported_anchors(&voices, &durations, &ShortTurnEvidence::default());
        assert_eq!(anchors, vec![0]);
        // The cluster has a supported identity even when this short turn does not.
        assert_eq!(
            supported_assignment(&[0.1, 0.9949874], 1, &anchors, &voices),
            0
        );
    }

    #[test]
    fn similar_short_fragments_merge_but_unsupported_turns_keep_their_group() {
        let voices = BTreeMap::from([(0, vec![1.0, 0.0]), (1, vec![0.8, 0.6])]);
        let durations = BTreeMap::from([(0, 60.0), (1, 2.0)]);
        let anchors = select_supported_anchors(&voices, &durations, &ShortTurnEvidence::default());
        assert_eq!(anchors, vec![0]);
        assert_eq!(supported_assignment(&voices[&1], 1, &anchors, &voices), 0);
        assert_eq!(supported_assignment(&[0.0, 1.0], 2, &anchors, &voices), 2);
    }

    /// Keep ordinary windows unchanged.
    #[test]
    fn embed_window_passthrough_for_normal_turn() {
        let n = 16000 * 600; // Ten minutes of PCM
        assert_eq!(embed_window(10.0, 40.0, 16000, n), Some((160_000, 640_000)));
    }

    /// Expand short turns around the midpoint.
    #[test]
    fn embed_window_widens_short_turn() {
        let n = 16000 * 600;
        let (a, b) = embed_window(100.0, 100.1, 16000, n).unwrap();
        assert_eq!(b - a, (EMBED_MIN_SECONDS * 16000.0) as usize);
    }

    /// Center-crop long turns to TitaNet's safe window.
    #[test]
    fn embed_window_caps_long_turn_at_max() {
        let n = 16000 * 600;
        let (a, b) = embed_window(10.0, 183.6, 16000, n).unwrap();
        assert_eq!(b - a, (EMBED_MAX_SECONDS * 16000.0) as usize);
        // Take 60 seconds on either side of 96.8 s.
        assert_eq!(a, ((96.8 - 60.0) * 16000.0) as usize);
    }

    /// Clamp to PCM bounds and return None for empty windows.
    #[test]
    fn embed_window_clamps_and_rejects_empty() {
        assert!(embed_window(5.0, 6.0, 16000, 0).is_none()); // Empty PCM
        let (a, b) = embed_window(-1.0, 0.2, 16000, 16000).unwrap(); // Expand then clamp at the start
        assert!(a < b && b <= 16000);
    }

    /// Rank eligible clusters by duration, longest first.
    #[test]
    fn select_anchors_sorted_by_duration_desc() {
        let mut centroid: BTreeMap<i32, Vec<f32>> = BTreeMap::new();
        centroid.insert(0, vec![1.0, 0.0]);
        centroid.insert(1, vec![0.0, 1.0]);
        let mut dur: BTreeMap<i32, f32> = BTreeMap::new();
        dur.insert(0, 20.0);
        dur.insert(1, 40.0);
        assert_eq!(select_anchors(&centroid, &dur), vec![1, 0]); // Cluster 1 leads with 40 s
    }
}
