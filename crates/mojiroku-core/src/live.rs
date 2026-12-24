//! The live captions of a running recording (ADR-0017, ADR-0073).
//!
//! The microphone and the system audio are transcribed on their own, so each caption knows its
//! side and its time, and two people who talk at once both get their line. Each track keeps only
//! the audio that has no final caption yet. The caller reads the audio, owns the turn on the GPU,
//! and shows and saves the lines.

use std::borrow::Cow;
use std::collections::VecDeque;

use crate::crosstalk::LiveCrosstalk;
use crate::merge::track_shifts_ms;
use crate::store::{CaptionTrack, SavedLiveCaption};
use crate::stt::{SttEngine, WhisperStt};
use crate::{Result, Segment};

/// Less audio gives Whisper too little context.
const MIN_TAIL_MS: u64 = 2_000;
/// The end can still change with the next words.
const COMMIT_GUARD_MS: u64 = 1_500;
/// After this much audio without a final line, the lines become final as they are.
const MAX_TAIL_MS: u64 = 14_000;
/// Audio that waits for its turn. More does not fit into one Whisper window of 30 seconds.
const MAX_WAITING_MS: u64 = 28_000;
/// Keep this much before the first word.
const LEAD_IN_MS: u64 = 1_000;
/// Final lines on the screen. All of them are saved.
const MAX_LINES: usize = 80;
/// Without a voice detection model, quieter audio counts as silence.
const SILENCE_RMS: f32 = 1e-3;

/// One caption. The times are those of its own track.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveLine {
    /// Stays the same when the line becomes final, and is unique across both tracks.
    pub id: u64,
    pub track: CaptionTrack,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// Will not change any more.
    pub committed: bool,
    /// The language its audio was transcribed in (Issue #357).
    pub language: Option<String>,
}

impl LiveLine {
    pub fn to_saved(&self) -> SavedLiveCaption {
        SavedLiveCaption {
            caption_id: self.id as i64,
            text: self.text.clone(),
            committed: self.committed,
            track: Some(self.track),
            start_ms: Some(self.start_ms),
            end_ms: Some(self.end_ms),
        }
    }
}

/// What the captions need from the speech models.
pub trait LiveStt {
    /// Where somebody talks, in ms from the start of the audio.
    fn speech(&self, pcm: &[f32]) -> Result<Vec<(u64, u64)>>;
    fn transcribe(&self, pcm: &[f32], language: Option<&str>) -> Result<Vec<Segment>>;
}

impl LiveStt for WhisperStt {
    fn speech(&self, pcm: &[f32]) -> Result<Vec<(u64, u64)>> {
        if let Some(speech) = self.speech_ms(pcm)? {
            return Ok(speech);
        }
        let energy = pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len().max(1) as f32;
        Ok(if energy.sqrt() < SILENCE_RMS {
            Vec::new()
        } else {
            vec![(0, samples_to_ms(pcm.len()))]
        })
    }

    fn transcribe(&self, pcm: &[f32], language: Option<&str>) -> Result<Vec<Segment>> {
        Ok(SttEngine::transcribe(self, pcm, language)?.segments)
    }
}

fn samples_to_ms(samples: usize) -> u64 {
    samples as u64 / 16
}

/// One track: its audio without a final caption, and its lines that can still change.
#[derive(Default)]
struct Track {
    pcm: Vec<f32>,
    /// The time in the track where `pcm` ends.
    end_ms: u64,
    final_lines: u64,
    provisional: Vec<LiveLine>,
}

impl Track {
    fn tail_ms(&self) -> u64 {
        samples_to_ms(self.pcm.len())
    }

    fn start_ms(&self) -> u64 {
        self.end_ms.saturating_sub(self.tail_ms())
    }

    fn push(&mut self, pcm: &[f32], start_ms: u64) {
        // Audio is missing in between. Some samples more or less come from the change of the rate.
        if start_ms > self.end_ms + 100 {
            self.pcm.clear();
            self.provisional.clear();
        }
        self.pcm.extend_from_slice(pcm);
        self.end_ms = start_ms + samples_to_ms(pcm.len());
    }

    fn drop_front(&mut self, ms: u64) {
        let samples = (ms as usize * 16).min(self.pcm.len());
        self.pcm.drain(..samples);
    }
}

/// The captions of one recording.
#[derive(Default)]
pub struct LiveCaptions {
    mic: Option<Track>,
    system: Option<Track>,
    /// How much later the microphone started than the system audio.
    mic_offset_ms: i64,
    crosstalk: LiveCrosstalk,
    /// The last final lines, in the order in which people began to speak.
    committed: VecDeque<LiveLine>,
}

impl LiveCaptions {
    pub fn new(mic: bool, system: bool) -> Self {
        Self {
            mic: mic.then(Track::default),
            system: system.then(Track::default),
            ..Self::default()
        }
    }

    /// The same offset as in the final transcript (`merge::merge_tracks`).
    pub fn set_mic_offset_ms(&mut self, mic_offset_ms: i64) {
        self.mic_offset_ms = mic_offset_ms;
    }

    fn track(&mut self, which: CaptionTrack) -> Option<&mut Track> {
        match which {
            CaptionTrack::Mic => self.mic.as_mut(),
            CaptionTrack::System => self.system.as_mut(),
        }
    }

    /// Add new audio of a track, 16 kHz mono, that begins at `start_ms` in this track.
    pub fn push(&mut self, which: CaptionTrack, pcm: &[f32], start_ms: u64) {
        if let Some(track) = self.track(which) {
            track.push(pcm, start_ms);
        }
        if self.mic.is_some() && self.system.is_some() {
            match which {
                CaptionTrack::Mic => self.crosstalk.push_mic(pcm, start_ms),
                CaptionTrack::System => self.crosstalk.push_system(pcm, start_ms),
            }
        }
    }

    /// The tracks with enough new audio. The others come first: they are what the user waits for.
    pub fn waiting(&self) -> Vec<CaptionTrack> {
        let tracks = [
            (CaptionTrack::System, &self.system),
            (CaptionTrack::Mic, &self.mic),
        ];
        let waiting = |track: &Option<Track>| {
            let track = track.as_ref();
            track.is_some_and(|track| track.tail_ms() >= MIN_TAIL_MS)
        };
        let tracks = tracks.into_iter().filter(|(_, track)| waiting(track));
        tracks.map(|(which, _)| which).collect()
    }

    /// After a long wait for the GPU, or when Whisper failed: keep only the newest audio.
    pub fn forget_old_audio(&mut self) {
        for track in [&mut self.mic, &mut self.system].into_iter().flatten() {
            track.drop_front(track.tail_ms().saturating_sub(MAX_WAITING_MS));
        }
    }

    /// Transcribe the new audio of one track. Returns the lines that became final. On an error the
    /// lines and the audio stay for the next try.
    pub fn advance(
        &mut self,
        which: CaptionTrack,
        stt: &dyn LiveStt,
        language: Option<&str>,
    ) -> Result<Vec<LiveLine>> {
        let mic_offset_ms = self.mic_offset_ms;
        let hears_others = which == CaptionTrack::Mic && self.system.is_some();
        let track = match which {
            CaptionTrack::Mic => self.mic.as_mut(),
            CaptionTrack::System => self.system.as_mut(),
        };
        let Some(track) = track else {
            return Ok(Vec::new());
        };
        let (tail_ms, start_ms) = (track.tail_ms(), track.start_ms());
        let can_change = tail_ms.saturating_sub(COMMIT_GUARD_MS);

        let mut speech = if track.pcm.iter().all(|s| *s == 0.0) {
            Vec::new()
        } else {
            stt.speech(&track.pcm)?
        };
        let mut pcm = Cow::Borrowed(track.pcm.as_slice());
        if hears_others {
            let crosstalk = &self.crosstalk;
            speech.retain(|&(from, to)| {
                let leak = crosstalk.is_leak(start_ms + from, start_ms + to, mic_offset_ms);
                if leak {
                    // Whisper would write what the others say once more, or a stock phrase.
                    let end = (to as usize * 16).min(pcm.len());
                    let from = (from as usize * 16).min(end);
                    pcm.to_mut()[from..end].fill(0.0);
                }
                !leak
            });
        }
        let Some(&(first_word, _)) = speech.first() else {
            track.provisional.clear();
            track.drop_front(can_change);
            return Ok(Vec::new());
        };

        let segments = stt.transcribe(&pcm, language)?;
        drop(pcm);
        // These have their final text. Whisper's segments can overlap, so a later one may end first.
        // Only a run from the start becomes final: the open lines behind it keep their numbers.
        let final_run = segments.iter().take_while(|s| s.end_ms <= can_change);
        let mut finals = final_run.count();
        if finals == 0 && tail_ms > MAX_TAIL_MS {
            // Somebody talks without a pause. Dropping the audio alone would lose these words.
            finals = segments.len();
        }
        let done_ms = match segments[..finals].iter().map(|s| s.end_ms).max() {
            None if tail_ms > MAX_TAIL_MS => Some(can_change),
            done_ms => done_ms,
        };
        let mut lines = Vec::new();
        for (index, segment) in segments.iter().enumerate() {
            let (from, to) = (start_ms + segment.start_ms, start_ms + segment.end_ms);
            let text = segment.text.trim();
            if text.is_empty() || hears_others && self.crosstalk.is_leak(from, to, mic_offset_ms) {
                continue;
            }
            // Odd numbers for the microphone, so that the tracks do not have to share a counter.
            let number = track.final_lines + lines.len() as u64;
            lines.push(LiveLine {
                id: number * 2 + u64::from(which == CaptionTrack::Mic),
                track: which,
                start_ms: from,
                end_ms: to,
                text: text.to_string(),
                committed: index < finals,
                language: language.map(str::to_string),
            });
        }
        track.drop_front(done_ms.unwrap_or_else(|| first_word.saturating_sub(LEAD_IN_MS)));
        let (done, open): (Vec<_>, Vec<_>) = lines
            .into_iter()
            .partition(|line: &LiveLine| line.committed);
        track.final_lines += done.len() as u64;
        track.provisional = open;

        for line in &done {
            if hears_others {
                self.crosstalk
                    .learn(line.start_ms, line.end_ms, mic_offset_ms);
            }
            let order = self.order(line);
            let after = self.committed.iter().rposition(|l| self.order(l) <= order);
            self.committed
                .insert(after.map_or(0, |after| after + 1), line.clone());
        }
        while self.committed.len() > MAX_LINES {
            self.committed.pop_front();
        }
        Ok(done)
    }

    /// When a line begins in the recording. Both tracks share this time.
    pub fn start_in_recording_ms(&self, line: &LiveLine) -> u64 {
        let (mic, system) = track_shifts_ms(self.mic_offset_ms);
        line.start_ms
            + match line.track {
                CaptionTrack::Mic => mic,
                CaptionTrack::System => system,
            }
    }

    fn order(&self, line: &LiveLine) -> (u64, u64) {
        (self.start_in_recording_ms(line), line.id)
    }

    /// The lines that can still change, of both tracks.
    pub fn provisional(&self) -> Vec<LiveLine> {
        let tracks = [&self.mic, &self.system].into_iter().flatten();
        let lines = tracks.flat_map(|track| track.provisional.iter().cloned());
        let mut lines: Vec<LiveLine> = lines.collect();
        lines.sort_by_key(|line| self.order(line));
        lines
    }

    /// What the screen shows, in the order in which people began to speak.
    pub fn lines(&self) -> Vec<LiveLine> {
        let mut lines: Vec<LiveLine> = self.committed.iter().cloned().collect();
        lines.extend(self.provisional());
        lines.sort_by_key(|line| self.order(line));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::CaptionTrack::{Mic, System};
    use super::*;
    use std::cell::Cell;

    /// Every stretch of sound is one phrase, named after its start and its loudness in the audio.
    #[derive(Default)]
    struct Fake {
        runs: Cell<usize>,
        broken: Cell<bool>,
    }

    impl LiveStt for Fake {
        fn speech(&self, pcm: &[f32]) -> Result<Vec<(u64, u64)>> {
            let mut spans: Vec<(u64, u64)> = Vec::new();
            for (ms, sample) in pcm.iter().step_by(16).enumerate() {
                let ms = ms as u64;
                match spans.last_mut() {
                    _ if *sample == 0.0 => {}
                    Some(span) if ms <= span.1 + 50 => span.1 = ms + 1,
                    _ => spans.push((ms, ms + 1)),
                }
            }
            Ok(spans)
        }

        fn transcribe(&self, pcm: &[f32], _: Option<&str>) -> Result<Vec<Segment>> {
            self.runs.set(self.runs.get() + 1);
            if self.broken.get() {
                return Err(crate::CoreError::Model("broken".into()));
            }
            let phrase = |(start_ms, end_ms): (u64, u64)| Segment {
                idx: 0,
                start_ms,
                end_ms,
                text: format!("{:.3}", pcm[start_ms as usize * 16].abs()),
                speaker_id: None,
            };
            Ok(self.speech(pcm)?.into_iter().map(phrase).collect())
        }
    }

    /// A recording with phrases as (start ms, end ms, level).
    fn sound(total_ms: usize, phrases: &[(usize, usize, f32)]) -> Vec<f32> {
        let mut pcm = vec![0.0; total_ms * 16];
        for &(start, end, level) in phrases {
            for (n, sample) in pcm[start * 16..end * 16].iter_mut().enumerate() {
                *sample = if n % 2 == 0 { level } else { -level };
            }
        }
        pcm
    }

    /// Play the tracks as the worker reads them, every 3.5 seconds.
    fn play(captions: &mut LiveCaptions, stt: &Fake, mic: &[f32], system: &[f32]) -> Vec<LiveLine> {
        let mut done = Vec::new();
        let total = mic.len().max(system.len());
        let step = 3_500 * 16;
        for from in (0..total).step_by(step) {
            for (which, pcm) in [(System, system), (Mic, mic)] {
                if let Some(new) = pcm.get(from..(from + step).min(pcm.len())) {
                    captions.push(which, new, samples_to_ms(from));
                }
            }
            for which in captions.waiting() {
                done.extend(captions.advance(which, stt, Some("ja")).unwrap());
            }
        }
        done
    }

    fn shown(captions: &LiveCaptions) -> Vec<(CaptionTrack, u64)> {
        let lines = captions.lines().into_iter();
        lines.map(|line| (line.track, line.start_ms)).collect()
    }

    const VOICE: f32 = 0.06;
    const LEAK: f32 = 0.003;

    #[test]
    fn both_sides_get_their_line_in_the_order_in_which_they_began() {
        let mic = sound(14_000, &[(500, 5_000, VOICE), (9_000, 9_500, VOICE)]);
        let system = sound(14_000, &[(4_000, 6_500, VOICE), (7_000, 8_000, VOICE)]);
        let mut captions = LiveCaptions::new(true, true);
        play(&mut captions, &Fake::default(), &mic, &system);
        assert_eq!(
            shown(&captions),
            [(Mic, 500), (System, 4_000), (System, 7_000), (Mic, 9_000)]
        );
        assert!(captions.lines().iter().all(|line| line.committed));
        // The microphone started four seconds after the system audio.
        captions.set_mic_offset_ms(4_000);
        let first = &captions.lines()[0];
        assert_eq!((first.track, first.start_ms), (System, 4_000));
    }

    #[test]
    fn a_silent_track_costs_no_run_of_whisper() {
        let stt = Fake::default();
        let system = sound(21_000, &[(500, 2_000, VOICE)]);
        let mut captions = LiveCaptions::new(true, true);
        play(&mut captions, &stt, &sound(21_000, &[]), &system);
        assert_eq!(stt.runs.get(), 1);
        assert_eq!(shown(&captions), [(System, 500)]);
    }

    #[test]
    fn a_line_keeps_its_id_when_it_becomes_final_and_ids_are_unique() {
        let stt = Fake::default();
        let mut captions = LiveCaptions::new(true, true);
        let voice = sound(3_500, &[(1_000, 3_000, VOICE)]);
        captions.push(Mic, &voice, 0);
        captions.push(System, &voice, 0);
        for which in captions.waiting() {
            assert!(captions.advance(which, &stt, None).unwrap().is_empty());
        }
        let before = captions.lines();
        assert_eq!(before.len(), 2);
        assert_ne!(before[0].id, before[1].id);
        for which in [Mic, System] {
            captions.push(which, &sound(3_500, &[]), 3_500);
            captions.advance(which, &stt, None).unwrap();
        }
        let after = captions.lines();
        assert!(after.iter().all(|line| line.committed));
        let ids = |lines: &[LiveLine]| lines.iter().map(|line| line.id).collect::<Vec<_>>();
        assert_eq!(ids(&before), ids(&after));
    }

    #[test]
    fn the_screen_keeps_eighty_lines_and_every_line_is_handed_over() {
        let phrases: Vec<_> = (0..200)
            .map(|n| (n * 2_000 + 100, n * 2_000 + 1_000, VOICE))
            .collect();
        let system = sound(410_000, &phrases);
        let mut captions = LiveCaptions::new(false, true);
        let done = play(&mut captions, &Fake::default(), &[], &system);
        assert_eq!(done.len(), 200);
        let ids: Vec<_> = done.iter().map(|line| line.id).collect();
        assert_eq!(ids, (0..200).map(|n| n * 2).collect::<Vec<_>>());
        assert_eq!(captions.lines(), done[120..]);
    }

    #[test]
    fn the_others_do_not_appear_a_second_time_through_the_speakers() {
        let mic = sound(
            42_000,
            &[
                // Before the user has said a word.
                (1_100, 3_000, LEAK),
                (3_600, 5_100, LEAK),
                (10_000, 12_000, VOICE),
                (14_000, 16_000, VOICE),
                (18_000, 20_000, VOICE),
                (24_100, 27_000, LEAK),
                // A quiet word while nobody else talks.
                (33_000, 34_000, LEAK),
            ],
        );
        let system = sound(
            42_000,
            &[
                (1_000, 2_900, VOICE),
                (3_500, 5_000, VOICE),
                (24_000, 26_900, VOICE),
            ],
        );
        let stt = Fake::default();
        let mut captions = LiveCaptions::new(true, true);
        play(&mut captions, &stt, &mic, &system);
        let mic: Vec<_> = shown(&captions)
            .into_iter()
            .filter(|l| l.0 == Mic)
            .collect();
        assert_eq!(
            mic,
            [(Mic, 10_000), (Mic, 14_000), (Mic, 18_000), (Mic, 33_000)]
        );
    }

    #[test]
    fn a_reply_while_the_others_talk_stays_also_at_the_start() {
        // With headphones: nothing leaks. The user is quieter than the others.
        let mic = sound(10_500, &[(3_000, 4_000, 0.02)]);
        let system = sound(
            10_500,
            &[
                (500, 2_600, VOICE),
                (2_900, 5_200, VOICE),
                (5_600, 7_000, VOICE),
            ],
        );
        let mut captions = LiveCaptions::new(true, true);
        play(&mut captions, &Fake::default(), &mic, &system);
        assert!(shown(&captions).contains(&(Mic, 3_000)));
    }

    #[test]
    fn talking_without_a_pause_loses_no_words() {
        let system = sound(60_000, &[(0, 60_000, VOICE)]);
        let mut captions = LiveCaptions::new(false, true);
        let mut lines = play(&mut captions, &Fake::default(), &[], &system);
        lines.extend(captions.provisional());
        assert!(lines.len() > 2);
        let mut said_until = 0;
        for line in &lines {
            assert!(line.start_ms <= said_until + 1, "a gap before {line:?}");
            assert!(line.end_ms - line.start_ms <= MAX_TAIL_MS + 3_500);
            said_until = line.end_ms;
        }
        assert_eq!(said_until, 60_000);
    }

    #[test]
    fn a_line_inside_a_longer_one_does_not_take_its_number() {
        /// Whisper's times after the pauses were cut out and put back (`remap_segment`).
        struct Overlapping;
        impl LiveStt for Overlapping {
            fn speech(&self, pcm: &[f32]) -> Result<Vec<(u64, u64)>> {
                Ok(vec![(0, samples_to_ms(pcm.len()))])
            }
            fn transcribe(&self, _: &[f32], _: Option<&str>) -> Result<Vec<Segment>> {
                let spans = [(500, 7_000), (8_000, 8_600), (8_000, 8_300), (9_000, 9_900)];
                let segment = |(start_ms, end_ms)| Segment {
                    idx: 0,
                    start_ms,
                    end_ms,
                    text: format!("{start_ms}-{end_ms}"),
                    speaker_id: None,
                };
                Ok(spans.map(segment).to_vec())
            }
        }
        let mut captions = LiveCaptions::new(false, true);
        // Up to 8.5 seconds nothing can change any more.
        captions.push(System, &sound(10_000, &[(0, 10_000, VOICE)]), 0);
        let mut all = captions.advance(System, &Overlapping, None).unwrap();
        assert_eq!(all.len(), 1);
        captions.push(System, &sound(3_500, &[(0, 3_500, VOICE)]), 10_000);
        all.extend(captions.advance(System, &Overlapping, None).unwrap());
        all.extend(captions.provisional());
        let mut ids: Vec<u64> = all.iter().map(|line| line.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
    }

    #[test]
    fn missing_audio_leaves_the_times_right() {
        let stt = Fake::default();
        let mut captions = LiveCaptions::new(false, true);
        captions.push(System, &sound(3_500, &[(500, 3_500, VOICE)]), 0);
        captions.advance(System, &stt, None).unwrap();
        assert_eq!(captions.lines().len(), 1);
        captions.push(System, &sound(5_000, &[(1_000, 2_000, VOICE)]), 60_000);
        let done = captions.advance(System, &stt, None).unwrap();
        assert_eq!((done[0].start_ms, done[0].end_ms), (61_000, 62_000));
        assert_eq!(captions.lines(), done);
    }

    #[test]
    fn failures_and_pauses_keep_only_the_newest_audio() {
        let stt = Fake::default();
        stt.broken.set(true);
        let mut captions = LiveCaptions::new(true, true);
        for tick in 0..20 {
            for which in [Mic, System] {
                let voice = sound(3_500, &[(0, 3_500, VOICE)]);
                captions.push(which, &voice, tick * 3_500);
                assert!(captions.advance(which, &stt, None).is_err());
            }
            captions.forget_old_audio();
        }
        stt.broken.set(false);
        let mut lines = captions.advance(System, &stt, None).unwrap();
        lines.extend(captions.provisional());
        assert_eq!((lines[0].start_ms, lines[0].end_ms), (42_000, 70_000));
    }
}
