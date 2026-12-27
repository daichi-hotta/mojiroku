//! Meeting crosstalk: drop microphone segments that only contain the other participants
//! leaking into the microphone (ADR-0050).
//!
//! With speakers instead of headphones, the mic track also hears the remote side, far more
//! quietly than the owner's own voice. VAD rightly keeps it (it is speech), and Whisper turns
//! the faint copy into degraded text or a stock phrase such as "Thank you for watching"
//! next to the clean system-track transcript of the same words. This is not echo
//! cancellation: after transcription, each mic segment's level is compared with the system
//! track at the same moment and with the owner's usual speaking level.

use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;

use crate::schemas::{Segment, Transcript};
use crate::store::SavedLiveCaption;
use crate::Result;

/// The owner's voice and the leak are told apart in steps of this length.
const STEP_MS: u64 = 200;
/// 100 ms frames of 16 kHz PCM.
const FRAME_SAMPLES: usize = 1_600;
const FRAME_MS: i64 = 100;
/// A segment's level is its loudest 300 ms, so pauses inside it (a Whisper segment can span
/// a VAD gap) do not make the owner's speech look quiet.
const LEVEL_WINDOW_FRAMES: usize = 3;

/// The system track has speech during the segment (dBFS over the segment).
pub const SYSTEM_ACTIVE_DBFS: f32 = -45.0;
/// The level of the others in a usual call: three quarters of their speech are quieter. Measured: -17 to -21.
const USUAL_CALL_DBFS: f32 = -20.0;
/// Anything this far below the loudest speech is a pause, and so is anything not this much above the noise.
const PAUSE_BELOW_DB: f32 = 40.0;
const SPEECH_ABOVE_NOISE_DB: f32 = 10.0;
/// People pause for one frame at least this often (10 s). What is heard without any pause is noise.
const NOISE_WINDOW_FRAMES: usize = 100;
/// Quieter than any noise that could become speech.
const SILENCE_DBFS: f32 = -80.0;
const NOISE_MARGIN_DB: f32 = 5.0;
const HIGHEST_GAIN_DB: f32 = 20.0;
/// A leaked segment is quieter on the mic than on the system track, and at least this far
/// below the owner's own speaking level. A loud reply over someone else is kept.
pub const BELOW_OWN_VOICE_DB: f32 = 10.0;
/// Own-voice segments, used to learn the owner's level: the mic is at least this much
/// louder than the system track.
const OWN_VOICE_LEAD_DB: f32 = 20.0;
/// A sentence belongs to the others when the owner speaks in no more than this part of its loud time ...
const OWN_SHARE: f64 = 0.3;
/// ... and the others in at least this much of it, because the times of a sentence are estimates ...
const FEWEST_LEAKED_MS: u64 = 1_000;
/// ... and the owner never says as much as this in the whole segment with only short pauses, because that is
/// more than a 「はい」. Whisper often writes several Japanese sentences as one, and the times of the sentences
/// are estimates, so nobody can tell which one it belongs to.
const SHORTEST_TURN_MS: u64 = 1_200;
/// The longest pause in such a turn. The others can say 「うん」 in it.
const TURN_PAUSE_MS: u64 = 1_000;
/// What the owner's time may be too short by for a sentence: words begin and end softly, and people say
/// 「ありがとうございます」 quickly.
const SPARE_MS: u64 = 500;
/// How far below their usual level the owner can talk when the others are silent.
const SOFT_DB: f32 = 16.0;
/// Two moments of the owner with no longer pause between them are one phrase.
const PAUSE_MS: u64 = 400;
/// With headphones the microphone only has the noise of the room while the others talk. A leak is at least
/// this much louder.
const ABOVE_BACKGROUND_DB: f32 = 10.0;
/// Without this many own-voice segments the level is unknown and nothing is dropped.
const OWN_VOICE_MIN_SEGMENTS: usize = 3;

/// Mean-square energy per 100 ms frame of 16 kHz mono PCM, so the PCM itself can be
/// released before segments are compared.
#[derive(Default)]
pub struct Envelope {
    frames: Vec<f32>,
    /// Audio after the last whole frame, only while a recording runs ([`Envelope::push`]).
    rest: Vec<f32>,
    /// What [`Envelope::from_system_pcm`] added to the level of the track.
    raised_by_db: f32,
}

fn to_dbfs(mean_square: f32) -> f32 {
    10.0 * mean_square.max(1e-12).log10()
}

/// The level that `percent` of `levels` are below.
fn percentile(mut levels: Vec<f32>, percent: usize) -> Option<f32> {
    levels.sort_unstable_by(f32::total_cmp);
    levels.get(levels.len() * percent / 100).copied()
}

fn mean_square(frame: &[f32]) -> f32 {
    frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32
}

impl Envelope {
    pub fn from_pcm(pcm: &[f32]) -> Self {
        Self {
            frames: pcm.chunks(FRAME_SAMPLES).map(mean_square).collect(),
            rest: Vec::new(),
            raised_by_db: 0.0,
        }
    }

    /// The whole system track. In a quiet call the others can be below [`SYSTEM_ACTIVE_DBFS`], and somebody who
    /// hears them badly turns the loudspeakers up. So a quiet track is raised to the level of a usual one.
    pub fn from_system_pcm(pcm: &[f32]) -> Self {
        let mut envelope = Self::from_pcm(pcm);
        envelope.raised_by_db = envelope.gain_of_a_quiet_call();
        let gain = 10f32.powf(envelope.raised_by_db / 10.0);
        envelope.frames.iter_mut().for_each(|e| *e *= gain);
        envelope
    }

    fn gain_of_a_quiet_call(&self) -> f32 {
        let db: Vec<f32> = self.frames.iter().map(|e| to_dbfs(*e)).collect();
        let quietest = db
            .chunks(NOISE_WINDOW_FRAMES)
            .map(|window| window.iter().copied().fold(f32::INFINITY, f32::min));
        let Some(noise) = percentile(quietest.collect(), 90) else {
            return 0.0;
        };
        let noise = noise.max(SILENCE_DBFS);
        let audible = db.iter().copied().filter(|level| *level > SILENCE_DBFS);
        // A single loud sound, such as a chime, is not the level of the speech.
        let Some(loudest) = percentile(audible.collect(), 95) else {
            return 0.0;
        };
        let pause = (loudest - PAUSE_BELOW_DB).max(noise + SPEECH_ABOVE_NOISE_DB);
        let speech = db.iter().copied().filter(|level| *level > pause);
        let Some(speech) = percentile(speech.collect(), 75) else {
            return 0.0;
        };
        let to_usual = USUAL_CALL_DBFS - speech;
        // The noise must not become speech.
        let to_noise = SYSTEM_ACTIVE_DBFS - NOISE_MARGIN_DB - noise;
        to_usual.min(to_noise).clamp(0.0, HIGHEST_GAIN_DB)
    }

    /// Whether the microphone is so much louder than this track that only the owner can be talking. Noise that
    /// was raised with the track counts with the level it really has.
    fn leaves_only_the_owner(&self, mic_db: f32, system_db: f32) -> bool {
        let raised_noise = match system_db > SYSTEM_ACTIVE_DBFS {
            true => 0.0,
            false => self.raised_by_db,
        };
        mic_db - (system_db - raised_noise) >= OWN_VOICE_LEAD_DB
    }

    /// Add audio of a running recording that begins at `start_ms`. Audio that was never read
    /// counts as silence, so that the frames keep their time.
    pub fn push(&mut self, pcm: &[f32], start_ms: u64) {
        let start = (start_ms as i64 / FRAME_MS) as usize;
        if start > self.frames.len() + 1 {
            self.rest.clear();
            self.frames.resize(start, 0.0);
        }
        self.rest.extend_from_slice(pcm);
        let whole = self.rest.len() / FRAME_SAMPLES * FRAME_SAMPLES;
        let frames = self.rest[..whole].chunks(FRAME_SAMPLES).map(mean_square);
        self.frames.extend(frames);
        self.rest.drain(..whole);
    }

    /// Level in dBFS of the loudest 300 ms in `[start_ms, end_ms)` (all of it when shorter),
    /// or `None` when that lies outside the audio.
    pub fn dbfs(&self, start_ms: i64, end_ms: i64) -> Option<f32> {
        let first = (start_ms.max(0) / FRAME_MS) as usize;
        let last = ((end_ms.max(0) + FRAME_MS - 1) / FRAME_MS) as usize;
        let last = last.min(self.frames.len());
        if first >= last {
            return None;
        }
        let span = &self.frames[first..last];
        let width = span.len().min(LEVEL_WINDOW_FRAMES);
        let loudest = span
            .windows(width)
            .map(|window| window.iter().sum::<f32>() / width as f32)
            .fold(0.0, f32::max);
        Some(to_dbfs(loudest))
    }
}

/// What [`drop_mic_crosstalk`] decided, for the diagnostic line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrosstalkReport {
    /// `None` when too few segments, captions and seconds have only the owner to judge (nothing dropped).
    pub own_voice_dbfs: Option<f32>,
    /// Segments of which nothing is left, and the others.
    pub dropped: usize,
    pub kept: usize,
    /// Single sentences dropped from a segment, also when it was the only one in it.
    pub sentences: usize,
}

/// The owner's level, and whether only single seconds tell it. That is less certain, so a segment then goes
/// away only when the others are heard in the minutes around it.
#[derive(Clone, Copy)]
pub struct OwnLevel {
    dbfs: f32,
    from_seconds: bool,
}

/// Remove mic segments that look like the system track leaking into the microphone.
///
/// Segment times are mic-track times. `mic_offset_ms` is the recording's stored offset (the
/// mic track started that much later), so mic time `t` is system time `t + mic_offset_ms`,
/// whichever sign it has (the same convention as [`crate::merge::merge_tracks`]).
/// `own_elsewhere` is the owner's level when the segments do not tell it.
pub fn drop_mic_crosstalk(
    mic: &mut Transcript,
    mic_env: &Envelope,
    system_env: &Envelope,
    mic_offset_ms: i64,
    own_elsewhere: Option<OwnLevel>,
) -> CrosstalkReport {
    drop_leaks(
        mic,
        mic_env,
        system_env,
        mic_offset_ms,
        own_elsewhere,
        |_| true,
    )
}

/// [`drop_mic_crosstalk`] that looks for single sentences only in the segments that `has_sentences` takes.
fn drop_leaks(
    mic: &mut Transcript,
    mic_env: &Envelope,
    system_env: &Envelope,
    mic_offset_ms: i64,
    own_elsewhere: Option<OwnLevel>,
    has_sentences: impl Fn(&Segment) -> bool,
) -> CrosstalkReport {
    let levels: Vec<Option<(f32, f32)>> = mic
        .segments
        .iter()
        .map(|s| levels((s.start_ms, s.end_ms), mic_env, system_env, mic_offset_ms))
        .collect();
    let from_lines = |dbfs| OwnLevel {
        dbfs,
        from_seconds: false,
    };
    let level = own_voice_dbfs(&levels, system_env)
        .map(from_lines)
        .or(own_elsewhere);
    let Some(OwnLevel {
        dbfs: own,
        from_seconds,
    }) = level
    else {
        return CrosstalkReport {
            own_voice_dbfs: None,
            dropped: 0,
            kept: mic.segments.len(),
            sentences: 0,
        };
    };
    let mut report = CrosstalkReport {
        own_voice_dbfs: Some(own),
        dropped: 0,
        kept: 0,
        sentences: 0,
    };
    let voices = Voices::new(mic_env, system_env, mic_offset_ms, own);
    for (segment, level) in std::mem::take(&mut mic.segments).into_iter().zip(levels) {
        let span = (segment.start_ms, segment.end_ms);
        let leak_level = voices.leak_level(voices.minutes_around(span));
        let can_tell = !from_seconds || leak_level.is_some();
        let seems_leaked = matches!(level, Some((m, y)) if is_leak(m, y, own));
        if can_tell && seems_leaked && !voices.owner_has_a_turn(span, leak_level) {
            report.dropped += 1;
            continue;
        }
        let (parts, sentences) = match leak_level.filter(|_| has_sentences(&segment)) {
            Some(silence) => voices.without_the_others(segment, silence),
            None => (vec![segment], 0),
        };
        report.dropped += usize::from(parts.is_empty());
        report.kept += usize::from(!parts.is_empty());
        report.sentences += sentences;
        mic.segments.extend(parts);
    }
    report
}

/// The two tracks of a meeting and the owner's level, to tell who says a sentence.
struct Voices<'a> {
    mic: &'a Envelope,
    system: &'a Envelope,
    mic_offset_ms: i64,
    own: f32,
    /// Below this level the microphone hears nobody, over the whole meeting.
    silence: f32,
}

/// Where the owner talks and where only the others are heard, in steps of 200 ms.
#[derive(Default)]
struct Heard {
    own: Vec<(u64, u64)>,
    leaked: Vec<(u64, u64)>,
}

impl Heard {
    /// How long each of them is heard from `start_ms` to `end_ms`.
    fn ms(&self, start_ms: u64, end_ms: u64) -> (u64, u64) {
        let within = |spans: &[(u64, u64)]| -> u64 {
            spans
                .iter()
                .map(|(start, end)| (*end).min(end_ms).saturating_sub((*start).max(start_ms)))
                .sum()
        };
        (within(&self.own), within(&self.leaked))
    }

    /// When the owner talks, with the short pauses and soft syllables between two loud moments.
    fn phrases(&self) -> Vec<(u64, u64)> {
        let mut phrases: Vec<(u64, u64)> = Vec::new();
        for &(start, end) in &self.own {
            match phrases.last_mut() {
                Some(last) if start <= last.1 + PAUSE_MS => last.1 = end,
                _ => phrases.push((start, end)),
            }
        }
        phrases
    }

    /// Whether the owner says more than a word or two.
    fn has_a_turn(&self) -> bool {
        let (mut turn_ms, mut last_end) = (0, 0);
        self.phrases().iter().any(|&(start, end)| {
            if start > last_end + TURN_PAUSE_MS {
                turn_ms = 0;
            }
            turn_ms += end - start;
            last_end = end;
            turn_ms >= SHORTEST_TURN_MS
        })
    }
}

impl<'a> Voices<'a> {
    fn new(mic: &'a Envelope, system: &'a Envelope, mic_offset_ms: i64, own: f32) -> Self {
        let mut voices = Self {
            mic,
            system,
            mic_offset_ms,
            own,
            silence: f32::INFINITY,
        };
        voices.silence = voices.silence_in(voices.whole()).unwrap_or(f32::INFINITY);
        voices
    }

    /// The level that only a voice reaches, from the moments in the frames when nobody talks.
    fn silence_in(&self, frames: Range<i64>) -> Option<f32> {
        let quiet = self.level_while(frames, |at, _| {
            let start = (at * FRAME_MS) as u64;
            let others = self.others_dbfs((start, start + FRAME_MS as u64));
            others.is_some_and(|level| level < SYSTEM_ACTIVE_DBFS)
        });
        quiet.map(|level| level + ABOVE_BACKGROUND_DB)
    }

    /// The level above which the microphone hears the others in these frames, or `None` when they do not reach
    /// it. With headphones it has the same level while they talk as while nobody talks, and the owner's quiet
    /// words must not count as a leak.
    fn leak_level(&self, frames: Range<i64>) -> Option<f32> {
        let silence = self.silence_in(frames.clone()).unwrap_or(self.silence);
        self.level_while(frames, |_, system| system > SYSTEM_ACTIVE_DBFS + 10.0)
            .filter(|level| *level > silence)
            .map(|_| silence)
    }

    fn whole(&self) -> Range<i64> {
        0..self.mic.frames.len() as i64
    }

    /// The frames from 2 minutes before the moment to 2 minutes after it: people put headphones on or take
    /// them off during a meeting.
    fn minutes_around(&self, (start_ms, end_ms): (u64, u64)) -> Range<i64> {
        const AROUND_MS: i64 = 120_000;
        let start = start_ms as i64 - AROUND_MS;
        let end = end_ms as i64 + AROUND_MS;
        let whole = self.whole();
        (start / FRAME_MS).max(0)..(end / FRAME_MS).min(whole.end)
    }

    /// The usual level of the microphone, in dBFS, in the frames when the owner is silent and that `counts`
    /// takes by their number and the level of the system track: a quarter of them is quieter, because the owner also breathes and moves. `None`
    /// without 3 seconds of it. A muted microphone gives zeros, which tell nothing.
    fn level_while(&self, frames: Range<i64>, counts: impl Fn(i64, f32) -> bool) -> Option<f32> {
        const MUTED_DBFS: f32 = -100.0;
        const FEWEST_FRAMES: usize = 30;
        let around = |at: i64, ms: i64| {
            let (start, end) = (at * FRAME_MS - ms, (at + 1) * FRAME_MS + ms);
            let system = (start + self.mic_offset_ms, end + self.mic_offset_ms);
            Some((
                self.mic.dbfs(start, end)?,
                self.system.dbfs(system.0, system.1)?,
            ))
        };
        let mut levels: Vec<f32> = frames
            .filter(|&at| {
                around(at, 500).is_some_and(|(mic, _)| mic < self.own - BELOW_OWN_VOICE_DB)
            })
            .filter_map(|at| around(at, 0).map(|(mic, system)| (at, mic, system)))
            .filter(|&(at, mic, system)| mic > MUTED_DBFS && counts(at, system))
            .map(|(_, mic, _)| mic)
            .collect();
        levels.sort_unstable_by(f32::total_cmp);
        (levels.len() >= FEWEST_FRAMES).then(|| levels[levels.len() / 4])
    }

    /// The loudest that the others are in the step and in the moment before it, which can still echo.
    fn others_dbfs(&self, (start_ms, end_ms): (u64, u64)) -> Option<f32> {
        const ECHO_MS: i64 = 400;
        let start = start_ms as i64 + self.mic_offset_ms - ECHO_MS;
        self.system.dbfs(start, end_ms as i64 + self.mic_offset_ms)
    }

    /// Whether the microphone cannot have `mic` from the others in this step: they are silent, or a noise on
    /// their side is clearly quieter.
    fn is_no_echo(&self, step: (u64, u64), mic: f32) -> bool {
        const LOUDER_DB: f32 = 6.0;
        self.others_dbfs(step)
            .is_none_or(|level| level < SYSTEM_ACTIVE_DBFS.max(mic - LOUDER_DB))
    }

    fn heard(&self, (start_ms, end_ms): (u64, u64), silence: f32) -> Heard {
        let mut heard = Heard::default();
        for at in (start_ms..end_ms).step_by(STEP_MS as usize) {
            let step = (at, (at + STEP_MS).min(end_ms));
            let (start, end) = (step.0 as i64, step.1 as i64);
            let Some(mic) = self.mic.dbfs(start, end) else {
                continue;
            };
            // Nobody is heard before the system track begins and after it ends.
            let (start, end) = (start + self.mic_offset_ms, end + self.mic_offset_ms);
            let system = self.system.dbfs(start, end).unwrap_or(f32::NEG_INFINITY);
            let is_loud = mic >= self.own - BELOW_OWN_VOICE_DB;
            // Nobody else is heard there, so it is the owner in a softer voice.
            let is_soft = mic >= self.own - SOFT_DB && mic > silence && self.is_no_echo(step, mic);
            if is_loud || is_soft {
                heard.own.push(step);
            } else if is_leak(mic, system, self.own) && mic > silence {
                heard.leaked.push(step);
            }
        }
        heard
    }

    /// Whether the owner talks for a while in it, perhaps softly, before or after the others.
    fn owner_has_a_turn(&self, span: (u64, u64), leak_level: Option<f32>) -> bool {
        self.heard(span, leak_level.unwrap_or(self.silence))
            .has_a_turn()
    }

    /// The segment without the sentences in which the owner says no more than a word or two, such as
    /// 「はい」, and the number of these sentences. That word is as loud as a whole answer, so the loudest
    /// moment does not tell. Each run of the other sentences becomes a segment.
    fn without_the_others(&self, segment: Segment, silence: f32) -> (Vec<Segment>, usize) {
        // Whisper hears 30 seconds at a time. A longer line spans a pause, and its times tell nothing.
        const LONGEST_MS: u64 = 30_000;
        if segment.end_ms.saturating_sub(segment.start_ms) > LONGEST_MS {
            return (vec![segment], 0);
        }
        let heard = self.heard((segment.start_ms, segment.end_ms), silence);
        let phrases = heard.phrases();
        if heard.has_a_turn() {
            return (vec![segment], 0);
        }
        let of_others = |s: &Segment| {
            let (own, leaked) = heard.ms(s.start_ms, s.end_ms);
            leaked >= FEWEST_LEAKED_MS
                && !can_be_two(&s.text)
                && own as f64 <= OWN_SHARE * (own + leaked) as f64
        };
        let mut speech = [&heard.own[..], &heard.leaked[..]].concat();
        speech.sort_unstable();
        let sentences = crate::merge::sentences(&segment, &speech);
        let mut keep: Vec<bool> = sentences.iter().map(|s| !of_others(s)).collect();
        // The times of the sentences are estimates, and they can put the owner's voice into the sentence next to
        // theirs. So every sentence stays that the owner had the time to say.
        let own: u64 = phrases.iter().map(|(start, end)| end - start).sum();
        for (keep, sentence) in keep.iter_mut().zip(&sentences) {
            *keep |= ms_to_say(&sentence.text) <= own + SPARE_MS;
        }
        let dropped = keep.iter().filter(|keep| !**keep).count();
        if dropped == 0 {
            return (vec![segment], 0);
        }
        let mut parts: Vec<Segment> = Vec::new();
        let mut goes_on = false;
        for (sentence, keep) in sentences.into_iter().zip(keep) {
            match parts.last_mut().filter(|_| goes_on) {
                Some(last) if keep => {
                    last.end_ms = sentence.end_ms;
                    last.text.push_str(&sentence.text);
                }
                _ if keep => parts.push(sentence),
                _ => {}
            }
            goes_on = keep;
        }
        for part in &mut parts {
            part.text = part.text.trim().to_string();
        }
        // Where the owner is silent the estimate is wrong. Their words belong where they are heard, but not past
        // another sentence that stays. The one that takes as long to say as they are heard goes first.
        let mut wrong: Vec<(u64, usize, (u64, u64))> = Vec::new();
        for (n, part) in parts.iter().enumerate() {
            if heard.ms(part.start_ms, part.end_ms).0 == 0 {
                let differs = |p: &(u64, u64)| (p.1 - p.0).abs_diff(usual_ms(&part.text));
                wrong.extend(phrases.iter().map(|p| (differs(p), n, *p)));
            }
        }
        wrong.sort_unstable();
        let mut moved: Vec<usize> = Vec::new();
        for (_, n, (start, end)) in wrong {
            let after = if n == 0 { 0 } else { parts[n - 1].end_ms };
            let before = parts.get(n + 1).map_or(u64::MAX, |next| next.start_ms);
            if !moved.contains(&n) && after <= start && end <= before {
                (parts[n].start_ms, parts[n].end_ms) = (start, end);
                moved.push(n);
            }
        }
        (parts, dropped)
    }
}

/// Whether the words of a second person can begin in the middle of the sentence: after a mark, or after a
/// space in Japanese, which Whisper often writes instead of 「。」. `sentences` does not cut where it is unsure.
fn can_be_two(sentence: &str) -> bool {
    /// They stand between or around the words of one person.
    const INSIDE: &str = "、，,・'’‘\"“”「」『』【】（）()[]%％&＆$¥￥€£/／#＃+＋°℃℉";
    let text = sentence.trim_matches(|c: char| !c.is_alphanumeric());
    let japanese = text.contains(|c: char| c.is_alphabetic() && u32::from(c) >= 0x3000);
    text.char_indices().any(|(at, c)| {
        let (before, after) = (&text[..at], &text[at + c.len_utf8()..]);
        // "version 2.5", "15:00", "follow-up", "3〜4"
        let in_a_word = (!"?!".contains(c) && c.is_ascii_punctuation() || "〜～".contains(c))
            && before.ends_with(|c: char| c.is_ascii_alphanumeric())
            && after.starts_with(|c: char| c.is_ascii_alphanumeric());
        match c {
            _ if c.is_alphanumeric() || in_a_word => false,
            _ if c.is_whitespace() => japanese,
            '・' => after.starts_with('・'),
            // 「気温は-5度」
            '-' | '−' | '－' => !after.starts_with(char::is_numeric),
            '.' => !crate::merge::needs_next_word(&text[..=at], after.trim()),
            _ => !INSIDE.contains(c),
        }
    })
}

/// The least time in which anybody says the text: 10 letters a second, or 20 in the Latin alphabet. A digit counts
/// as much as a Japanese letter. People usually say about 8 in Japanese and 15 in English.
fn ms_to_say(text: &str) -> u64 {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| {
            if c < '\u{250}' && !c.is_ascii_digit() {
                50
            } else {
                100
            }
        })
        .sum()
}

/// How long the text usually takes. Even 「はい」 takes about half a second.
fn usual_ms(text: &str) -> u64 {
    (ms_to_say(text) * 5 / 4).max(500)
}

/// Level of the mic and of the system track from `start_ms` to `end_ms` of the mic track.
fn levels(
    (start_ms, end_ms): (u64, u64),
    mic_env: &Envelope,
    system_env: &Envelope,
    mic_offset_ms: i64,
) -> Option<(f32, f32)> {
    let (start, end) = (start_ms as i64, end_ms as i64);
    let mic_db = mic_env.dbfs(start, end)?;
    let system_db = system_env.dbfs(start + mic_offset_ms, end + mic_offset_ms)?;
    Some((mic_db, system_db))
}

/// Add the words that only the live captions have (ADR-0077), then [`drop_mic_crosstalk`]. In this order
/// a leak that both transcripts have is matched and goes away with its segment. Captions that are
/// leaks add nothing. They are shorter than segments, so more of them hold nothing but the owner:
/// they tell the owner's level when the segments do not.
fn with_live_words(
    mic: &mut Transcript,
    captions: &[SavedLiveCaption],
    mic_env: &Envelope,
    system_env: &Envelope,
    mic_offset_ms: i64,
) -> CrosstalkReport {
    let level = |span| levels(span, mic_env, system_env, mic_offset_ms);
    let in_captions: Vec<_> = captions
        .iter()
        .map(|c| c.start_ms.zip(c.end_ms).and_then(level))
        .collect();
    let in_segments = mic.segments.iter().map(|s| level((s.start_ms, s.end_ms)));
    let level_from = |dbfs, from_seconds| OwnLevel { dbfs, from_seconds };
    let elsewhere = own_voice_dbfs(&in_captions, system_env)
        .map(|dbfs| level_from(dbfs, false))
        .or_else(|| {
            let dbfs = own_by_seconds(mic_env, system_env, mic_offset_ms)?;
            Some(level_from(dbfs, true))
        });
    let own = own_voice_dbfs(&in_segments.collect::<Vec<_>>(), system_env)
        .map(|dbfs| level_from(dbfs, false))
        .or(elsewhere);
    let mut captions = captions.to_vec();
    if let Some(OwnLevel { dbfs, from_seconds }) = own {
        let voices = Voices::new(mic_env, system_env, mic_offset_ms, dbfs);
        captions.retain(|caption| {
            let Some(span) = caption.start_ms.zip(caption.end_ms) else {
                return true;
            };
            let is_leak = level(span).is_some_and(|(mic, system)| is_leak(mic, system, dbfs));
            if !is_leak {
                return true;
            }
            let leak_level = voices.leak_level(voices.minutes_around(span));
            let can_tell = !from_seconds || leak_level.is_some();
            !can_tell || voices.owner_has_a_turn(span, leak_level)
        });
    }
    let texts: HashSet<String> = mic.segments.iter().map(|s| s.text.clone()).collect();
    crate::combine::add_missing_words(mic, &captions);
    // Added words end with 「、」 where a sentence of the captions ends, so one sentence can have two people.
    let is_unchanged = |s: &Segment| texts.contains(&s.text);
    drop_leaks(
        mic,
        mic_env,
        system_env,
        mic_offset_ms,
        elsewhere,
        is_unchanged,
    )
}

/// Decode both meeting tracks again for their levels, add the words that only `captions` have
/// (ADR-0077) and apply [`drop_mic_crosstalk`].
/// Best effort: a track that cannot be decoded leaves the mic transcript unchanged. Stop is
/// checked before each decode (ADR-0046).
pub fn filter_mic_track(
    mic: &mut Transcript,
    captions: &[SavedLiveCaption],
    mic_path: &Path,
    system_path: &Path,
    mic_offset_ms: i64,
) -> Result<Option<CrosstalkReport>> {
    if mic.segments.is_empty() {
        return Ok(None);
    }
    // One track's PCM at a time; only the small envelopes are kept.
    let envelope = |path: &Path, of: fn(&[f32]) -> Envelope| -> Result<Option<Envelope>> {
        crate::cancel::check()?;
        Ok(match crate::audio::decode_to_pcm16k_mono(path) {
            Ok(pcm) => Some(of(&pcm)),
            Err(error) => {
                eprintln!("meeting crosstalk: skipped, could not decode a track: {error}");
                None
            }
        })
    };
    let Some(mic_env) = envelope(mic_path, Envelope::from_pcm)? else {
        return Ok(None);
    };
    let Some(system_env) = envelope(system_path, Envelope::from_system_pcm)? else {
        return Ok(None);
    };
    let report = with_live_words(mic, captions, &mic_env, &system_env, mic_offset_ms);
    eprintln!(
        "meeting crosstalk: own voice {}, dropped {} of {} mic segments, {} sentences",
        report
            .own_voice_dbfs
            .map_or("unknown".to_string(), |db| format!("{db:.1} dBFS")),
        report.dropped,
        report.dropped + report.kept,
        report.sentences,
    );
    Ok(Some(report))
}

fn is_leak(mic_db: f32, system_db: f32, own_db: f32) -> bool {
    system_db > SYSTEM_ACTIVE_DBFS && mic_db < system_db && mic_db < own_db - BELOW_OWN_VOICE_DB
}

/// The decision of [`drop_mic_crosstalk`] while the recording runs, for the live captions
/// (Issue #472). The owner's level is learned from the lines so far. Until it is known, only audio
/// that rises and falls with the system track counts as a leak.
#[derive(Default)]
pub struct LiveCrosstalk {
    mic: Envelope,
    system: Envelope,
    own_voice: Vec<Option<(f32, f32)>>,
}

impl LiveCrosstalk {
    pub fn push_mic(&mut self, pcm: &[f32], start_ms: u64) {
        self.mic.push(pcm, start_ms);
    }

    pub fn push_system(&mut self, pcm: &[f32], start_ms: u64) {
        self.system.push(pcm, start_ms);
    }

    fn levels(&self, start_ms: i64, end_ms: i64, mic_offset_ms: i64) -> Option<(f32, f32)> {
        let mic = self.mic.dbfs(start_ms, end_ms)?;
        let system = self
            .system
            .dbfs(start_ms + mic_offset_ms, end_ms + mic_offset_ms)?;
        Some((mic, system))
    }

    /// Remember how loud a final line of the microphone was, if it was clearly the owner.
    pub fn learn(&mut self, start_ms: u64, end_ms: u64, mic_offset_ms: i64) {
        let levels = self.levels(start_ms as i64, end_ms as i64, mic_offset_ms);
        if levels.is_some_and(|(mic, system)| self.system.leaves_only_the_owner(mic, system)) {
            self.own_voice.push(levels);
        }
    }

    /// Whether this part of the microphone only holds the others. Times are mic-track times.
    pub fn is_leak(&self, start_ms: u64, end_ms: u64, mic_offset_ms: i64) -> bool {
        let (start, end) = (start_ms as i64, end_ms as i64);
        let Some((mic, system)) = self.levels(start, end, mic_offset_ms) else {
            return false;
        };
        match own_voice_dbfs(&self.own_voice, &self.system) {
            Some(own) => is_leak(mic, system, own),
            None => {
                system > SYSTEM_ACTIVE_DBFS
                    && mic < system - BELOW_SYSTEM_DB
                    && self.follows_system(start, end, mic_offset_ms)
            }
        }
    }

    /// Whether the microphone rises and falls with the system track in this part and the second
    /// before and after it.
    fn follows_system(&self, start_ms: i64, end_ms: i64, mic_offset_ms: i64) -> bool {
        let (mic, system) = (&self.mic.frames, &self.system.frames);
        // The sound needs a moment from the speakers to the microphone.
        (0..=LONGEST_DELAY_FRAMES).any(|delay| {
            // The same moment in the system track. It can lie before its start or after its end.
            let shift = mic_offset_ms / FRAME_MS - delay;
            let first = ((start_ms - AROUND_MS) / FRAME_MS).max(0).max(-shift);
            let last = ((end_ms + AROUND_MS) / FRAME_MS)
                .min(mic.len() as i64)
                .min(system.len() as i64 - shift);
            last - first >= FEWEST_FRAMES && {
                let part = |shift| (first + shift) as usize..(last + shift) as usize;
                correlation(&mic[part(0)], &system[part(shift)]) >= FOLLOWS
            }
        })
    }
}

/// Two people who greet each other at the same time also rise and fall together, but about equally
/// loud. A leak is far quieter than its source.
const BELOW_SYSTEM_DB: f32 = 10.0;
/// Audio before and after a short phrase that also decides whether it follows the system track.
const AROUND_MS: i64 = 1_000;
/// 400 ms: the way from the system track through the speakers into the microphone.
const LONGEST_DELAY_FRAMES: i64 = 4;
/// In less than 1.5 seconds two voices can rise and fall together by chance.
const FEWEST_FRAMES: i64 = 15;
/// Two voices that talk at the same time reach about 0.3.
const FOLLOWS: f32 = 0.6;

/// How much two tracks rise and fall together, from -1 to 1, by their levels in dB. Anything 30 dB
/// below the loudest frame counts as silence.
fn correlation(a: &[f32], b: &[f32]) -> f32 {
    let levels = |frames: &[f32]| -> Vec<f32> {
        let db = frames.iter().map(|e| 10.0 * e.max(1e-12).log10());
        let db: Vec<f32> = db.collect();
        let floor = db.iter().copied().fold(f32::MIN, f32::max) - 30.0;
        let mean = db.iter().map(|x| x.max(floor)).sum::<f32>() / db.len() as f32;
        db.iter().map(|x| x.max(floor) - mean).collect()
    };
    let (a, b) = (levels(a), levels(b));
    let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
    let size = (product(&a, &a) * product(&b, &b)).sqrt();
    if size > 0.0 {
        product(&a, &b) / size
    } else {
        0.0
    }
}

/// The owner's level from single seconds. In lively talk hardly a segment has only one voice. A second is
/// often quieter than the loudest moment of a segment, so the louder ones count. `None` when the microphone
/// does not hear the others: then nothing has to go, and a quiet remark of the owner would.
fn own_by_seconds(mic_env: &Envelope, system_env: &Envelope, mic_offset_ms: i64) -> Option<f32> {
    const FEWEST_SECONDS: usize = 10;
    let seconds = mic_env.frames.len() as u64 * FRAME_MS as u64 / 1_000;
    let mut own: Vec<f32> = (0..seconds)
        .filter_map(|s| {
            levels(
                (s * 1_000, (s + 1) * 1_000),
                mic_env,
                system_env,
                mic_offset_ms,
            )
        })
        .filter(|(mic, system)| {
            *mic > SYSTEM_ACTIVE_DBFS && system_env.leaves_only_the_owner(*mic, *system)
        })
        .map(|(mic, _)| mic)
        .collect();
    own.sort_unstable_by(f32::total_cmp);
    let own = (own.len() >= FEWEST_SECONDS).then(|| own[own.len() * 3 / 4])?;
    let voices = Voices::new(mic_env, system_env, mic_offset_ms, own);
    voices.leak_level(voices.whole()).map(|_| own)
}

/// Median mic level of the segments where the system track is clearly quieter.
fn own_voice_dbfs(levels: &[Option<(f32, f32)>], system_env: &Envelope) -> Option<f32> {
    let mut own: Vec<f32> = levels
        .iter()
        .flatten()
        .filter(|(m, y)| system_env.leaves_only_the_owner(*m, *y))
        .map(|(m, _)| *m)
        .collect();
    if own.len() < OWN_VOICE_MIN_SEGMENTS {
        return None;
    }
    own.sort_unstable_by(f32::total_cmp);
    let mid = own.len() / 2;
    Some(if own.len().is_multiple_of(2) {
        (own[mid - 1] + own[mid]) / 2.0
    } else {
        own[mid]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16 kHz PCM: a square wave of `amplitude` inside each `(start_ms, end_ms)` span.
    fn pcm(total_ms: usize, spans: &[(usize, usize, f32)]) -> Vec<f32> {
        let mut samples = vec![0.0; total_ms * 16];
        for &(start, end, amplitude) in spans {
            for (n, sample) in samples[start * 16..end * 16].iter_mut().enumerate() {
                *sample = if n % 2 == 0 { amplitude } else { -amplitude };
            }
        }
        samples
    }

    fn transcript(spans: &[(u64, u64)]) -> Transcript {
        Transcript {
            language: Some("ja".into()),
            segments: spans
                .iter()
                .map(|&(start_ms, end_ms)| Segment {
                    idx: 0,
                    start_ms,
                    end_ms,
                    text: format!("{start_ms}"),
                    speaker_id: None,
                })
                .collect(),
        }
    }

    fn texts(t: &Transcript) -> Vec<&str> {
        t.segments.iter().map(|s| s.text.as_str()).collect()
    }

    const OWN: f32 = 0.06; // about -24 dBFS
    const LEAK: f32 = 0.003; // about -50 dBFS
    const NOISE: f32 = 0.0003; // about -70 dBFS
    const REMOTE: f32 = 0.06;

    #[test]
    fn envelope_levels_and_bounds() {
        let env = Envelope::from_pcm(&pcm(2_000, &[(0, 1_000, 0.5)]));
        let loud = env.dbfs(0, 1_000).unwrap();
        assert!((loud - 20.0 * 0.5f32.log10()).abs() < 0.01, "{loud}");
        // The loudest 300 ms decides, so trailing silence does not lower the level.
        assert!((env.dbfs(0, 2_000).unwrap() - loud).abs() < 0.01);
        // Shorter than 300 ms: the mean over the whole span.
        assert!((env.dbfs(900, 1_100).unwrap() - (loud - 3.01)).abs() < 0.05);
        assert!(env.dbfs(1_000, 2_000).unwrap() < -100.0);
        assert_eq!(env.dbfs(5_000, 6_000), None);
        assert_eq!(env.dbfs(500, 500), None);
    }

    /// Speech with a short pause in each second.
    fn talk(
        from_s: usize,
        to_s: usize,
        amplitude: f32,
    ) -> impl Iterator<Item = (usize, usize, f32)> {
        (from_s..to_s).map(move |s| (s * 1_000, s * 1_000 + 800, amplitude))
    }

    /// The level of the first second with speech in a system track of 100 s, and what was added to it.
    fn raised(spans: Vec<(usize, usize, f32)>, at_s: i64) -> (f32, f32) {
        let env = Envelope::from_system_pcm(&pcm(100_000, &spans));
        let round = |x: f32| (x * 10.0).round() / 10.0;
        let level = env.dbfs(at_s * 1_000, (at_s + 1) * 1_000).unwrap();
        (round(level), round(env.raised_by_db))
    }

    #[test]
    fn a_quiet_call_is_raised_to_the_level_of_a_usual_one() {
        // A usual call and a loud one stay.
        assert_eq!(raised(talk(20, 60, 0.1).collect(), 20), (-20.0, 0.0));
        assert_eq!(raised(talk(20, 60, 0.5).collect(), 20).1, 0.0);
        // The others at -40 and at -60 dBFS.
        assert_eq!(raised(talk(20, 60, 0.01).collect(), 20), (-20.0, 20.0));
        assert_eq!(raised(talk(20, 60, 0.001).collect(), 20), (-40.0, 20.0));
        // They talk all the time.
        assert_eq!(raised(talk(0, 100, 0.01).collect(), 20), (-20.0, 20.0));
        // A chime at -3 dBFS does not hide that they are quiet.
        let chime = std::iter::once((0, 500, 0.7)).chain(talk(20, 60, 0.004));
        assert_eq!(raised(chime.collect(), 20).1, 20.0);
        assert_eq!(raised(Vec::new(), 20), (-120.0, 0.0));
        let empty = Envelope::from_system_pcm(&[]);
        assert!(empty.dbfs(0, 1_000).is_none());
    }

    #[test]
    fn noise_does_not_become_speech() {
        // Only noise, at -54 dBFS.
        assert_eq!(raised(vec![(0, 100_000, 0.002)], 20).1, 0.0);
        // Everybody is muted for a while, then an open microphone brings noise at -50 dBFS and usual speech.
        let noise = std::iter::once((30_000, 100_000, 0.00316));
        let usual = noise.chain(talk(40, 55, 0.1)).collect();
        assert_eq!(raised(usual, 35), (-50.0, 0.0));
        // Quiet speech over noise at -60 dBFS: the noise stays below the level of speech.
        let noise = std::iter::once((30_000, 100_000, 0.001));
        let quiet = noise.chain(talk(40, 55, 0.01)).collect();
        assert_eq!(raised(quiet, 35), (-50.0, 10.0));
    }

    #[test]
    fn a_quiet_microphone_is_told_from_raised_noise() {
        // Noise at -65 dBFS becomes -50. The owner talks at -33.
        let noise = std::iter::once((0, 100_000, 0.00056));
        let system = noise.chain(talk(40, 60, 0.01)).collect::<Vec<_>>();
        let system = Envelope::from_system_pcm(&pcm(100_000, &system));
        assert!((system.raised_by_db - 15.0).abs() < 0.2);
        let mic = Envelope::from_pcm(&pcm(100_000, &[(0, 30_000, 0.022)]));
        let line = |s: u64| levels((s * 1_000, s * 1_000 + 2_000), &mic, &system, 0);
        let own = own_voice_dbfs(&[line(0), line(5), line(10)], &system).unwrap();
        assert!((own + 33.2).abs() < 0.1);
        // The others are heard, however quiet their own track is.
        assert_eq!(
            own_voice_dbfs(&[line(41), line(45), line(50)], &system),
            None
        );
    }

    fn caption(start_ms: u64, end_ms: u64, text: &str) -> SavedLiveCaption {
        SavedLiveCaption {
            caption_id: start_ms as i64,
            text: text.into(),
            committed: true,
            track: None,
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
        }
    }

    #[test]
    fn words_of_the_live_captions_are_added_unless_they_leaked_in() {
        let own = [(0, 1_000), (2_000, 3_000), (4_000, 5_000), (6_000, 7_000)];
        let mut spans: Vec<_> = own.iter().map(|&(s, e)| (s, e, OWN)).collect();
        spans.push((10_000, 12_000, LEAK));
        let mic_env = Envelope::from_pcm(&pcm(20_000, &spans));
        let system_env = Envelope::from_pcm(&pcm(20_000, &[(10_000, 12_000, REMOTE)]));
        let mut t = transcript(&own.map(|(s, e)| (s as u64, e as u64))[..3]);
        let captions = [
            caption(4_000, 5_000, "4000"),
            caption(6_000, 7_000, "my own words"),
            caption(10_000, 12_000, "words of the others"),
        ];
        with_live_words(&mut t, &captions, &mic_env, &system_env, 0);
        assert_eq!(texts(&t), ["0", "2000", "4000", "my own words"]);
    }

    #[test]
    fn an_answer_stays_when_a_caption_puts_words_of_the_others_before_it() {
        let own = [
            (0, 1_000),
            (2_000, 3_000),
            (4_000, 5_000),
            (20_000, 20_600),
            (24_600, 25_600),
        ];
        let mut spans = vec![(0, 40_000, NOISE)];
        spans.extend(own.map(|(start, end)| (start, end, OWN)));
        spans.extend([(8_000, 16_000, LEAK), (20_600, 24_600, LEAK)]);
        let others = [(8_000, 16_000, REMOTE), (20_600, 24_600, REMOTE)];
        let mic = Envelope::from_pcm(&pcm(40_000, &spans));
        let system = Envelope::from_pcm(&pcm(40_000, &others));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (20_000, 25_600)]);
        t.segments[3].text = "そうですね。はい、わかりました。".into();
        let text = "そうですね 明日の会議の資料は木曜日までに皆さんにお送りするつもりです はい わかりました";
        with_live_words(&mut t, &[caption(20_000, 25_600, text)], &mic, &system, 0);
        let left = texts(&t)[3..].concat();
        assert!(
            left.contains("つもりです、") && left.ends_with("わかりました。"),
            "{left}"
        );
    }

    #[test]
    fn captions_tell_the_level_of_the_owner_when_the_segments_do_not() {
        // The others talk most of the time, so every segment also has their voice. The captions are
        // shorter: three of them hold only the owner.
        let own = [(0, 1_000), (4_000, 5_000), (8_000, 9_000)];
        let mut spans: Vec<_> = own.iter().map(|&(s, e)| (s, e, OWN)).collect();
        spans.extend([(1_000, 4_000, LEAK), (5_000, 8_000, LEAK)]);
        let mic_env = Envelope::from_pcm(&pcm(10_000, &spans));
        let others = [(1_000, 4_000, REMOTE), (5_000, 8_000, REMOTE)];
        let system_env = Envelope::from_pcm(&pcm(10_000, &others));
        let segments = [(0, 4_000), (5_000, 8_000), (8_000, 9_000)];
        let captions = own.map(|(start_ms, end_ms)| {
            caption(start_ms as u64, end_ms as u64, &start_ms.to_string())
        });
        for (captions, left) in [
            (&captions[..0], vec!["0", "5000", "8000"]),
            (&captions[..], vec!["0", "8000"]),
        ] {
            let mut t = transcript(&segments);
            with_live_words(&mut t, captions, &mic_env, &system_env, 0);
            assert_eq!(texts(&t), left);
        }
    }

    #[test]
    fn drops_faint_mic_copies_of_remote_speech_only() {
        // Own voice at 0-1, 2-3 and 4-5 s with a silent system track; remote speech at
        // 10-14 s leaks faintly into the mic; a loud reply at 12-13 s overlaps it.
        let mic = pcm(
            20_000,
            &[
                (0, 1_000, OWN),
                (2_000, 3_000, OWN),
                (4_000, 5_000, OWN),
                (10_000, 12_000, LEAK),
                (12_000, 13_000, OWN),
                (13_000, 14_000, LEAK),
            ],
        );
        let system = pcm(20_000, &[(10_000, 14_000, REMOTE)]);
        let mut t = transcript(&[
            (0, 1_000),
            (2_000, 3_000),
            (4_000, 5_000),
            (10_000, 12_000),
            (12_000, 13_000),
            (13_000, 14_000),
        ]);
        let report = drop_mic_crosstalk(
            &mut t,
            &Envelope::from_pcm(&mic),
            &Envelope::from_pcm(&system),
            0,
            None,
        );
        assert_eq!(texts(&t), ["0", "2000", "4000", "12000"]);
        assert_eq!((report.dropped, report.kept), (2, 4));
        assert!((report.own_voice_dbfs.unwrap() - 20.0 * OWN.log10()).abs() < 0.1);
    }

    #[test]
    fn keeps_a_short_reply_inside_a_long_segment() {
        // An 8 s mic segment (spanning a VAD gap) holds 0.5 s of the owner's voice while the
        // remote side talks throughout; the mean over 8 s would look like a leak.
        let mic = pcm(
            20_000,
            &[
                (0, 1_000, OWN),
                (2_000, 3_000, OWN),
                (4_000, 5_000, OWN),
                (10_000, 10_500, OWN),
                (10_500, 18_000, LEAK),
            ],
        );
        let system = pcm(20_000, &[(10_000, 18_000, REMOTE)]);
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 18_000)]);
        let report = drop_mic_crosstalk(
            &mut t,
            &Envelope::from_pcm(&mic),
            &Envelope::from_pcm(&system),
            0,
            None,
        );
        assert_eq!(report.dropped, 0);
    }

    #[test]
    fn single_seconds_tell_the_level_of_the_owner_in_lively_talk() {
        // The owner speaks for two seconds, then the others for two, and at the end nobody. No segment has one voice.
        let turns: Vec<usize> = (0..8).map(|n| n * 4_000).collect();
        let noise = [(0, 36_000, NOISE)].into_iter();
        let own = turns.iter().map(|&at| (at, at + 2_000, OWN));
        let leaks = turns.iter().map(|&at| (at + 2_000, at + 4_000, LEAK));
        let others = turns.iter().map(|&at| (at + 2_000, at + 4_000, REMOTE));
        let mic = Envelope::from_pcm(&pcm(
            36_000,
            &noise.chain(own).chain(leaks).collect::<Vec<_>>(),
        ));
        let system = Envelope::from_pcm(&pcm(36_000, &others.collect::<Vec<_>>()));
        let mut t = transcript(&[(1_000, 3_000), (5_000, 7_000), (10_000, 12_000)]);
        with_live_words(&mut t, &[], &mic, &system, 0);
        assert_eq!(texts(&t), ["1000", "5000"]);
    }

    #[test]
    fn single_seconds_tell_nothing_with_headphones() {
        // The same talk without a leak. The owner is quiet once, while the others talk.
        let turns: Vec<usize> = (0..8).map(|n| n * 4_000).collect();
        let own = turns.iter().map(|&at| (at, at + 2_000, OWN));
        let quiet = [(0, 32_000, NOISE), (10_000, 12_000, LEAK)];
        let others = turns.iter().map(|&at| (at + 2_000, at + 4_000, REMOTE));
        let mic = Envelope::from_pcm(&pcm(
            32_000,
            &quiet.into_iter().chain(own).collect::<Vec<_>>(),
        ));
        let system = Envelope::from_pcm(&pcm(32_000, &others.collect::<Vec<_>>()));
        let mut t = transcript(&[(1_000, 3_000), (5_000, 7_000), (10_000, 12_000)]);
        with_live_words(&mut t, &[], &mic, &system, 0);
        assert_eq!(texts(&t), ["1000", "5000", "10000"]);
    }

    #[test]
    fn single_seconds_tell_nothing_after_a_change_to_headphones() {
        // Lively talk with loudspeakers, and 4 minutes later a quiet remark with headphones.
        let turns: Vec<usize> = (0..8).map(|n| n * 4_000).collect();
        let mut heard = vec![(0, 300_000, NOISE)];
        heard.extend(turns.iter().map(|&at| (at, at + 2_000, OWN)));
        heard.extend(turns.iter().map(|&at| (at + 2_000, at + 4_000, LEAK)));
        heard.push((280_000, 282_000, OWN / 8.0));
        let mut others: Vec<_> = turns
            .iter()
            .map(|&at| (at + 2_000, at + 4_000, REMOTE))
            .collect();
        others.push((279_000, 283_000, REMOTE));
        let mic = Envelope::from_pcm(&pcm(300_000, &heard));
        let system = Envelope::from_pcm(&pcm(300_000, &others));
        let mut t = transcript(&[(1_000, 3_000), (10_000, 12_000), (280_000, 282_000)]);
        with_live_words(&mut t, &[], &mic, &system, 0);
        assert_eq!(texts(&t), ["1000", "280000"]);
        // Words that only the live captions have stay as well.
        let mut t = transcript(&[(1_000, 3_000), (10_000, 12_000), (280_000, 282_000)]);
        t.segments[2].text = "うちは、徒歩圏なのよ。".into();
        let live = [caption(280_000, 282_000, "うちは結果が徒歩圏なのよ")];
        with_live_words(&mut t, &live, &mic, &system, 0);
        assert!(texts(&t)[1].contains("結果が"), "{:?}", texts(&t));
    }

    #[test]
    fn a_soft_line_stays_when_the_others_begin_at_its_end() {
        // The owner talks 12 dB softer than usual for 5 seconds, and then somebody else for one.
        let mut heard = vec![(0, 40_000, NOISE), (20_000, 25_000, OWN / 4.0)];
        heard.extend([(0, 1_000, OWN), (2_000, 3_000, OWN), (4_000, 5_000, OWN)]);
        heard.extend([(8_000, 16_000, LEAK), (25_000, 26_000, LEAK)]);
        let others = [(8_000, 16_000, REMOTE), (25_000, 26_000, REMOTE)];
        let mic = Envelope::from_pcm(&pcm(40_000, &heard));
        let system = Envelope::from_pcm(&pcm(40_000, &others));
        let mut t = transcript(&[
            (0, 1_000),
            (2_000, 3_000),
            (4_000, 5_000),
            (8_000, 16_000),
            (20_000, 26_000),
        ]);
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(texts(&t), ["0", "2000", "4000", "20000"]);
    }

    #[test]
    fn words_of_the_others_do_not_stay_because_the_owner_agrees() {
        // The others talk from 10 to 18 s. The owner says a word in it at 14 s, and answers at 18 s.
        let mic = pcm(
            24_000,
            &[
                (0, 24_000, NOISE),
                (0, 1_000, OWN),
                (2_000, 3_000, OWN),
                (4_000, 5_000, OWN),
                (10_000, 14_000, LEAK),
                (14_000, 14_500, OWN),
                (14_500, 18_000, LEAK),
                (18_000, 19_000, OWN),
            ],
        );
        let system = pcm(24_000, &[(10_000, 18_000, REMOTE)]);
        let (mic, system) = (Envelope::from_pcm(&mic), Envelope::from_pcm(&system));
        let spans = [(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 20_000)];
        for (said, left) in [
            (
                "明日の会議の資料は木曜日までに皆さんにお送りするつもりです。わかりました。",
                Some((17_457, "わかりました。")),
            ),
            (
                "明日の会議の資料は木曜日までに皆さんにお送りするつもりです",
                None,
            ),
            // Whisper heard only the owner in all of it.
            ("はい。", Some((10_000, "はい。"))),
        ] {
            let mut t = transcript(&spans);
            t.segments[3].text = said.into();
            drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
            let last = t.segments.get(3).map(|s| (s.start_ms, s.text.as_str()));
            assert_eq!(last, left, "{said}");
        }
    }

    #[test]
    fn a_line_over_a_long_pause_is_not_judged() {
        // The owner says the words at 10 s. The others talk in the pause before the next line at 50 s.
        let own = [(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 13_000)];
        let mut spans: Vec<_> = own.iter().map(|&(s, e)| (s, e, OWN)).collect();
        spans.push((20_000, 40_000, LEAK));
        let mic = Envelope::from_pcm(&pcm(52_000, &spans));
        let system = Envelope::from_pcm(&pcm(52_000, &[(20_000, 40_000, REMOTE)]));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 50_000)]);
        t.segments[3].text =
            "明日の会議の資料は木曜日までにお送りします。皆さんで読んでおいてください。".into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(t.segments.len(), 4);
        assert!(t.segments[3].text.ends_with("ください。"));
    }

    /// What is left of a line when the owner speaks at `own` and the others at `others`, with the level that
    /// the microphone hears of them.
    fn judged(
        text: &str,
        line: (u64, u64),
        own: &[(usize, usize)],
        others: (usize, usize, f32),
    ) -> String {
        let left = judged_lines(text, line, own, others);
        left.into_iter().map(|(_, text)| text).collect()
    }

    /// The same with the start of each part.
    fn judged_lines(
        text: &str,
        line: (u64, u64),
        own: &[(usize, usize)],
        others: (usize, usize, f32),
    ) -> Vec<(u64, String)> {
        // The noise of the room, and a microphone that is muted for a while.
        let mut spans = vec![(0, 40_000, NOISE), (6_000, 9_000, 0.0)];
        spans.extend([(0, 1_000, OWN), (2_000, 3_000, OWN), (4_000, 5_000, OWN)]);
        spans.push(others);
        spans.extend(own.iter().map(|&(s, e)| (s, e, OWN)));
        let mic = Envelope::from_pcm(&pcm(40_000, &spans));
        let system = Envelope::from_pcm(&pcm(40_000, &[(others.0, others.1, REMOTE)]));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), line]);
        t.segments[3].text = text.into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        let left = t.segments.into_iter().skip(3);
        left.map(|s| (s.start_ms, s.text)).collect()
    }

    #[test]
    fn the_owners_sentences_stay_when_the_line_lasts_longer_than_their_speech() {
        for text in [
            "資料は明日までに送ります。ご確認をお願いします。",
            "We will send the contract before Friday. Please check it.",
        ] {
            let left = judged(
                text,
                (10_000, 20_000),
                &[(10_000, 13_000)],
                (13_000, 20_000, LEAK),
            );
            assert_eq!(left, text);
        }
    }

    #[test]
    fn a_line_in_which_the_owner_talks_for_a_while_stays_whole() {
        // The owner speaks for 3 seconds, and Whisper also wrote a sentence of the others. Its time is an estimate,
        // so it stays, too.
        let own = "資料は明日までに送ります。ご確認をお願いします。";
        let text = format!("{own}次の議題は来月の予算の見直しとその進め方についてなので資料の三ページ目を見てください。");
        let left = judged(
            &text,
            (10_000, 20_000),
            &[(10_000, 13_000)],
            (13_000, 20_000, LEAK),
        );
        assert_eq!(left, text);
        // No mark between the owner's words and those of the others.
        let text = "見積もりは金曜日に送りますのでそれまでに確認をお願いしたいと思っていますがいかがでしょうか";
        let left = judged(
            text,
            (10_000, 22_000),
            &[(10_000, 13_000)],
            (13_000, 22_000, LEAK),
        );
        assert_eq!(left, text);
    }

    #[test]
    fn a_reply_with_pauses_stays_next_to_a_long_sentence_of_the_others() {
        // The words of the owner after a leak of 8 seconds.
        let left = judged(
            "資料は木曜に送ります。はい、わかりました、お願いします。",
            (10_000, 20_000),
            &[(18_000, 18_400), (18_800, 19_200), (19_600, 20_000)],
            (10_000, 18_000, LEAK),
        );
        assert!(
            left.ends_with("はい、わかりました、お願いします。"),
            "{left}"
        );
        // One sentence of the owner with soft syllables, before a leak of 7 seconds.
        let text = "見積もりの金額はもう一度こちらで計算してから明日の朝に送ります";
        let left = judged(
            text,
            (10_000, 21_000),
            &[(10_000, 11_200), (11_600, 12_800), (13_400, 14_000)],
            (14_000, 21_000, LEAK),
        );
        assert_eq!(left, text);
        // A phrase of 3 seconds at the estimated border of two sentences.
        let own = "では金額はこちらで計算してから明日の朝までに送ります。";
        let text = format!("新しい見積もりがまだ届いていないので今週中にもらえますか。{own}");
        let left = judged(
            &text,
            (10_000, 22_000),
            &[(14_400, 15_400), (15_600, 16_600), (16_800, 17_600)],
            (10_000, 22_000, LEAK),
        );
        assert!(left.ends_with(own), "{left}");
    }

    #[test]
    fn an_answer_stays_when_whisper_writes_no_mark_before_it() {
        let text =
            "明日の会議の資料は木曜日までに皆さんにお送りするつもりですわかりましたお願いします";
        let others = (10_000, 18_000, LEAK);
        let left = judged(text, (10_000, 20_000), &[(18_000, 19_400)], others);
        assert_eq!(left, text);
        // With a pause between two phrases.
        let own = [(18_000, 18_800), (19_400, 20_200)];
        let left = judged(text, (10_000, 20_200), &own, others);
        assert_eq!(left, text);
        // It begins while the others finish, and the leak is heard in a soft moment of it.
        let own = [(18_000, 18_400), (18_600, 19_400)];
        let left = judged(text, (10_000, 20_000), &own, (10_000, 19_000, LEAK));
        assert_eq!(left, text);
        // The others say 「うん」 in the pause.
        let own = [(18_000, 19_400), (20_000, 21_000)];
        let left = judged(text, (10_000, 21_000), &own, (10_000, 20_000, LEAK));
        assert_eq!(left, text);
        // The same in the middle of a step.
        let own = [(18_000, 19_000), (19_800, 20_800)];
        let left = judged(text, (10_000, 20_800), &own, (10_000, 19_650, LEAK));
        assert_eq!(left, text);
        // A word in between is no turn.
        let left = judged(text, (10_000, 20_000), &[(14_000, 14_800)], others);
        assert_eq!(left, "");
    }

    #[test]
    fn a_long_sentence_of_the_others_does_not_take_the_owners_time() {
        // The estimates put the owner's voice into the long sentence.
        let long = "明日の会議の資料は木曜日までに皆さんにお送りするつもりです。";
        let others = (10_000, 22_000, LEAK);
        let reply = "はい、わかりました。";
        let text = format!("{long}{reply}");
        let left = judged(&text, (10_000, 22_000), &[(14_000, 15_000)], others);
        assert_eq!(left, reply);
        // A phrase that is a turn keeps the sentence around it, and the owner's own one.
        let text = format!("資料は明日までに送ります。{long}");
        let left = judged(&text, (10_000, 22_000), &[(15_000, 17_000)], others);
        assert_eq!(left, text);
        // The same with a sentence that the owner could just say in that time.
        let text = "資料は明日までに送ります。明日の会議の資料は木曜日までに送ります。";
        let left = judged(text, (10_000, 22_000), &[(15_000, 17_000)], others);
        assert_eq!(left, text);
        // And with one that needs less than twice the time of the reply.
        let text = format!("明日の会議の資料は木曜までに送ります。{reply}");
        let left = judged(&text, (10_000, 22_000), &[(14_000, 15_000)], others);
        assert_eq!(left, reply);
    }

    #[test]
    fn a_reply_that_goes_on_softly_stays() {
        // Loud for 0.4 seconds and then 12 dB softer, with a pause. The others are silent by then.
        let text = "明日の会議の資料は木曜日までに送ります。はい、その予定で進めます。";
        let mut spans = vec![(0, 40_000, NOISE), (6_000, 9_000, 0.0)];
        spans.extend([(0, 1_000, OWN), (2_000, 3_000, OWN), (4_000, 5_000, OWN)]);
        spans.extend([(10_000, 14_000, LEAK), (14_000, 14_400, OWN)]);
        let system = Envelope::from_pcm(&pcm(40_000, &[(10_000, 14_000, REMOTE)]));
        let judge = |spans: &[_], system: &Envelope| {
            let mic = Envelope::from_pcm(&pcm(40_000, spans));
            let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 18_000)]);
            t.segments[3].text = text.into();
            drop_mic_crosstalk(&mut t, &mic, system, 0, None);
            let left = t.segments[3..].iter().map(|s| s.text.as_str());
            left.collect::<String>()
        };
        assert_eq!(judge(&spans, &system), "");
        spans.extend([(14_400, 15_200, OWN / 4.0), (15_400, 17_000, OWN / 4.0)]);
        let reply = "はい、その予定で進めます。";
        assert!(judge(&spans, &system).ends_with(reply));
        // A microphone on the other side has a noise that is a little louder than silence.
        let noise = 10f32.powf((SYSTEM_ACTIVE_DBFS + 1.0) / 20.0);
        let others = [(10_000, 14_000, REMOTE), (14_000, 18_000, noise)];
        let system = Envelope::from_pcm(&pcm(40_000, &others));
        assert!(judge(&spans, &system).ends_with(reply));
    }

    #[test]
    fn a_soft_answer_with_a_loud_word_in_it_stays() {
        let text = "明日の会議の資料は木曜日までに送りますか？はい、その件は来週までに確認します。";
        let soft = OWN / 4.0;
        let mut spans = vec![(0, 40_000, NOISE), (6_000, 9_000, 0.0)];
        spans.extend([(0, 1_000, OWN), (2_000, 3_000, OWN), (4_000, 5_000, OWN)]);
        spans.extend([(10_000, 15_000, LEAK), (15_600, 16_400, soft)]);
        spans.extend([(16_400, 17_000, OWN), (17_000, 17_800, soft)]);
        let mic = Envelope::from_pcm(&pcm(40_000, &spans));
        let system = Envelope::from_pcm(&pcm(40_000, &[(10_000, 15_000, REMOTE)]));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 18_000)]);
        t.segments[3].text = text.into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        let left = &t.segments.last().unwrap().text;
        assert!(
            left.ends_with("はい、その件は来週までに確認します。"),
            "{left}"
        );
    }

    #[test]
    fn a_reply_stays_after_a_short_sentence_that_is_not_judged() {
        // The second sentence has less than a second of the leak at its estimated time.
        let others = "明日の会議の資料は木曜日までに皆さんにお送りするつもりですが、\
                      もし間に合わないときは前の日の夕方までに担当の方からそれぞれにご連絡を差し上げます。";
        let reply = "はい、わかりました。";
        let text = format!("{others}次の議題です。{reply}");
        let line = (10_000, 22_000);
        let left = judged(&text, line, &[(19_600, 20_600)], (10_000, 22_000, LEAK));
        assert_eq!(left, format!("次の議題です。{reply}"));
    }

    #[test]
    fn a_sentence_that_can_be_a_question_and_its_answer_stays() {
        let others = (10_000, 13_000, LEAK);
        for text in [
            "何か質問はありますか？とくにありません。",
            "何か質問はありますか？とだけ聞かれました。",
            "何か質問はありますか…とくにありません。",
            "何か質問はありますか...とくにありません。",
            "何か質問はありますか とくにありません",
            "明日の定例会議の開始時刻は15:00 わかりました",
            "来週の打ち合わせの場所はZoom 了解です",
        ] {
            let left = judged(text, (10_000, 13_800), &[(13_000, 13_800)], others);
            let (_, answer) = text.split_once(['？', '…', '.', ' ']).unwrap();
            assert!(left.ends_with(answer.trim_start_matches('.')), "{left}");
        }
    }

    #[test]
    fn an_english_answer_after_an_abbreviation_stays() {
        for text in [
            "Shall we start the review at 3 p.m. Okay, sounds good.",
            "I am really not sure about this one... Okay, sounds good.",
            "She said “we will send it to you on Friday.” Okay, sounds good.",
        ] {
            let others = (10_000, 14_000, LEAK);
            let left = judged(text, (10_000, 14_800), &[(14_000, 14_800)], others);
            assert_eq!(left, text);
        }
    }

    #[test]
    fn a_mark_in_the_middle_can_be_where_the_answer_begins() {
        for text in [
            "On Friday-- Okay.",
            "On Friday—okay.",
            "On Friday - okay.",
            "It takes 20 ms. Okay.",
            "「金曜日です」 はい",
            "金曜日です.はい",
            "金曜日です〜はい",
        ] {
            assert!(can_be_two(text), "{text}");
        }
        for text in [
            "Don't stop the follow-up of version 2.5, okay?",
            "The “big” one (at 15:00) costs $5 & 3%.",
            "Mr. Lee likes No. 3...",
            "明日の【京都】の気温は25℃から-5度、朝は−8度か－１０度です。",
            "It is -5 degrees today.",
            "- 明日、「東京・大阪」の15:00〜16:00です。」",
        ] {
            assert!(!can_be_two(text), "{text}");
        }
    }

    #[test]
    fn words_after_the_end_of_the_system_track_stay() {
        let mut heard = vec![(0, 40_000, NOISE), (24_000, 25_600, OWN)];
        heard.extend([(0, 1_000, OWN), (2_000, 3_000, OWN), (4_000, 5_000, OWN)]);
        heard.extend([(8_000, 16_000, LEAK), (20_000, 24_000, LEAK)]);
        let others = [(8_000, 16_000, REMOTE), (20_000, 24_000, REMOTE)];
        let mic = Envelope::from_pcm(&pcm(40_000, &heard));
        let system = Envelope::from_pcm(&pcm(24_000, &others));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (20_000, 25_600)]);
        let text = "明日の会議の資料は木曜日までにお送りしますありがとうございました";
        t.segments[3].text = text.into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(texts(&t)[3..], [text]);
    }

    #[test]
    fn a_title_does_not_keep_a_sentence_of_the_others() {
        for text in [
            "Tomorrow Dr. Smith will present the budget to all of us.",
            "I think that No. 3 is the best one of all of them.",
        ] {
            let others = (10_000, 14_000, LEAK);
            let left = judged(text, (10_000, 14_400), &[(14_000, 14_400)], others);
            assert_eq!(left, "");
        }
    }

    #[test]
    fn a_mark_at_the_end_does_not_keep_a_sentence_of_the_others() {
        let own = [(12_000, 12_400)];
        for text in [
            "「明日の会議には全員が参加できますか？」",
            "“Can everybody come to the meeting tomorrow morning?”",
            "売上は1,250,000円です。",
            "…明日の会議の資料をお送りするつもりです・・・",
        ] {
            let left = judged(text, (10_000, 16_000), &own, (10_000, 16_000, LEAK));
            assert_eq!(left, "", "{text}");
        }
    }

    #[test]
    fn an_answer_stays_when_its_estimated_time_is_in_the_next_sentence() {
        let text = "明日の会議の資料は木曜日までに皆さんにお送りするつもりですので確認をお願いできますかわかりました。\
                    それから来週の予定ですが、月曜日の午後に部屋を予約しましたので、皆さんその時間に必ず集まってください。";
        let others = (10_000, 22_400, LEAK);
        let left = judged(text, (10_000, 22_400), &[(16_000, 17_400)], others);
        assert_eq!(left, text);
    }

    #[test]
    fn a_short_yes_moves_to_where_the_owner_is_heard() {
        let text =
            "次の議題です。明日の会議の資料は木曜日までに皆さんにお送りするつもりです。はい。";
        let left = judged_lines(
            text,
            (10_000, 22_000),
            &[(14_000, 14_600)],
            (10_000, 22_000, LEAK),
        );
        assert_eq!(left.last().unwrap(), &(14_000, "はい。".to_string()));
    }

    #[test]
    fn quick_thanks_stay() {
        let line = (18_000, 22_000);
        for thanks in [
            "ありがとうございます。",
            "よろしくお願いします。",
            "Thank you very much.",
        ] {
            let left = judged(thanks, line, &[(18_000, 18_600)], (19_000, 22_000, LEAK));
            assert_eq!(left, thanks);
            let text =
                format!("明日の会議の資料は木曜日までに皆さんにお送りするつもりです。{thanks}");
            let left = judged(
                &text,
                (10_000, 18_600),
                &[(18_000, 18_600)],
                (10_000, 18_000, LEAK),
            );
            assert_eq!(left, thanks);
        }
    }

    #[test]
    fn soft_speech_after_a_pause_stays() {
        // 「はい。」 is loud. After 0.8 seconds the owner goes on 12 dB softer while nobody else talks.
        let own = "はい。資料の件はこちらで金曜日までに必ず確認します。";
        let text = format!(
            "{own}ありがとうございます、では次の議題は来月の予算の見直しとその進め方についてです。"
        );
        let mut spans = vec![(0, 40_000, NOISE), (6_000, 9_000, 0.0)];
        spans.extend([(0, 1_000, OWN), (2_000, 3_000, OWN), (4_000, 5_000, OWN)]);
        spans.extend([(10_000, 10_400, OWN), (11_200, 13_600, OWN / 4.0)]);
        spans.push((13_600, 20_000, LEAK));
        let mic = Envelope::from_pcm(&pcm(40_000, &spans));
        let system = Envelope::from_pcm(&pcm(40_000, &[(13_600, 20_000, REMOTE)]));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 20_000)]);
        t.segments[3].text = text.clone();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(texts(&t)[3..], [text]);
    }

    #[test]
    fn a_reply_that_stays_begins_where_the_owner_is_heard() {
        let mut spans = vec![(0, 40_000, NOISE), (6_000, 9_000, 0.0)];
        spans.extend([(0, 1_000, OWN), (2_000, 3_000, OWN), (4_000, 5_000, OWN)]);
        spans.extend([(10_000, 22_000, LEAK), (14_000, 15_000, OWN)]);
        let mic = Envelope::from_pcm(&pcm(40_000, &spans));
        let system = Envelope::from_pcm(&pcm(40_000, &[(10_000, 22_000, REMOTE)]));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 22_000)]);
        t.segments[3].text =
            "明日の会議の資料は木曜日までに皆さんにお送りするつもりです。はい、わかりました。"
                .into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        let reply = &t.segments[3];
        assert_eq!(reply.text, "はい、わかりました。");
        assert_eq!((reply.start_ms, reply.end_ms), (14_000, 15_000));
        // A sentence of the others that also stays does not take that time from the reply.
        t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 22_000)]);
        t.segments[3].text =
            "次の議題です。明日の会議の資料は木曜日までに皆さんにお送りするつもりです。はい、わかりました。".into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(texts(&t)[3..], ["次の議題です。", "はい、わかりました。"]);
        assert_eq!(t.segments[4].start_ms, 14_000);
        // The sentences keep their order.
        spans.extend([(14_000, 15_000, LEAK), (19_000, 20_000, OWN)]);
        let mic = Envelope::from_pcm(&pcm(40_000, &spans));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 22_000)]);
        t.segments[3].text = "はい。明日の会議の資料は木曜日までに送ります。了解です。".into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(texts(&t)[3..], ["はい。", "了解です。"]);
        assert!(t.segments[3].end_ms <= t.segments[4].start_ms);
    }

    #[test]
    fn a_short_sentence_of_the_others_does_not_take_the_time_of_a_reply() {
        // Both could be said in the second in which the owner talks. The estimates put it into the first one.
        let text = "次の議題はこれからです。はい、わかりました。";
        let others = (10_000, 22_000, LEAK);
        let left = judged(text, (10_000, 22_000), &[(14_000, 15_000)], others);
        assert_eq!(left, text);
        // The owner has no time for the second sentence, wherever they are heard.
        let text = "はい。木曜日の夕方に送りますね。";
        let left = judged(text, (10_000, 20_000), &[(19_000, 19_400)], others);
        assert_eq!(left, "はい。");
    }

    #[test]
    fn a_leak_early_in_the_meeting_tells_nothing_about_headphones_later() {
        // Loudspeakers from 10 s to 130 s. At 300 s the owner has headphones on, says a loud word and goes on quietly
        // while somebody else talks.
        let text = "はい、その資料は明日の朝までに必ず皆さんに送ります。";
        let quiet = OWN / 8.0;
        let mut spans = vec![(0, 330_000, NOISE), (0, 1_000, OWN), (2_000, 3_000, OWN)];
        spans.extend([(4_000, 5_000, OWN), (10_000, 130_000, LEAK)]);
        spans.extend([(300_000, 300_400, OWN), (301_000, 306_000, quiet)]);
        let mic = Envelope::from_pcm(&pcm(330_000, &spans));
        let others = [(10_000, 130_000, REMOTE), (290_000, 320_000, REMOTE)];
        let system = Envelope::from_pcm(&pcm(330_000, &others));
        let line = (300_000, 306_000);
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), line]);
        t.segments[3].text = text.into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(t.segments.last().unwrap().text, text);
        // The same in a room that is louder by then.
        spans[0] = (0, 180_000, NOISE);
        spans.insert(1, (180_000, 330_000, LEAK));
        let mic = Envelope::from_pcm(&pcm(330_000, &spans));
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), line]);
        t.segments[3].text = text.into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(t.segments.last().unwrap().text, text);
    }

    #[test]
    fn a_leak_is_found_after_a_change_to_a_quieter_room() {
        // The noise of the first room is louder than the leak in the second one.
        let text = "明日の会議の資料は木曜日までに皆さんにお送りするつもりです。わかりました。";
        let mut spans = vec![(0, 280_000, LEAK * 2.0), (280_000, 580_000, NOISE)];
        spans.extend([(0, 1_000, OWN), (2_000, 3_000, OWN), (4_000, 5_000, OWN)]);
        spans.extend([(500_000, 508_000, LEAK), (508_000, 509_000, OWN)]);
        let mic = Envelope::from_pcm(&pcm(580_000, &spans));
        let system = Envelope::from_pcm(&pcm(580_000, &[(500_000, 508_000, REMOTE)]));
        let line = (500_000, 509_000);
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), line]);
        t.segments[3].text = text.into();
        drop_mic_crosstalk(&mut t, &mic, &system, 0, None);
        assert_eq!(t.segments.last().unwrap().text, "わかりました。");
    }

    #[test]
    fn nothing_leaks_into_a_microphone_with_headphones() {
        let text = "資料は明日までに必ず皆さんに送ります。確認が終わったら来週の会議で話しましょう。それまでに質問があれば教えてください。";
        let own = [(10_000, 12_000), (29_000, 31_000)];
        let left = judged(text, (10_000, 31_000), &own, (12_000, 29_000, 0.0));
        assert_eq!(left, text);
        let left = judged(text, (10_000, 31_000), &own, (12_000, 29_000, NOISE));
        assert_eq!(left, text);
        // The same with loudspeakers.
        let own = [(10_000, 10_800)];
        let left = judged(text, (10_000, 31_000), &own, (12_000, 29_000, LEAK));
        assert_ne!(left, text);
    }

    #[test]
    fn keeps_everything_without_enough_own_voice_segments() {
        let mic = pcm(20_000, &[(0, 1_000, OWN), (10_000, 12_000, LEAK)]);
        let system = pcm(20_000, &[(10_000, 12_000, REMOTE)]);
        let mut t = transcript(&[(0, 1_000), (10_000, 12_000)]);
        let report = drop_mic_crosstalk(
            &mut t,
            &Envelope::from_pcm(&mic),
            &Envelope::from_pcm(&system),
            0,
            None,
        );
        assert_eq!(report.own_voice_dbfs, None);
        assert_eq!(t.segments.len(), 2);
    }

    #[test]
    fn keeps_quiet_mic_text_when_the_system_track_is_silent() {
        // Quiet own speech with nobody else talking is not crosstalk.
        let mic = pcm(
            20_000,
            &[
                (0, 1_000, OWN),
                (2_000, 3_000, OWN),
                (4_000, 5_000, OWN),
                (10_000, 12_000, LEAK),
            ],
        );
        let system = pcm(20_000, &[]);
        let mut t = transcript(&[(0, 1_000), (2_000, 3_000), (4_000, 5_000), (10_000, 12_000)]);
        drop_mic_crosstalk(
            &mut t,
            &Envelope::from_pcm(&mic),
            &Envelope::from_pcm(&system),
            0,
            None,
        );
        assert_eq!(t.segments.len(), 4);
    }

    #[test]
    fn compares_against_the_system_track_at_the_offset_time() {
        // The mic track started 2 s later: mic 8-10 s is system 10-12 s.
        let mic = pcm(
            20_000,
            &[
                (0, 1_000, OWN),
                (2_000, 3_000, OWN),
                (4_000, 5_000, OWN),
                (8_000, 10_000, LEAK),
            ],
        );
        let system = pcm(22_000, &[(10_000, 12_000, REMOTE)]);
        let spans = [(0, 1_000), (2_000, 3_000), (4_000, 5_000), (8_000, 10_000)];
        let mut aligned = transcript(&spans);
        drop_mic_crosstalk(
            &mut aligned,
            &Envelope::from_pcm(&mic),
            &Envelope::from_pcm(&system),
            2_000,
            None,
        );
        assert_eq!(aligned.segments.len(), 3);
        let mut ignored_offset = transcript(&spans);
        drop_mic_crosstalk(
            &mut ignored_offset,
            &Envelope::from_pcm(&mic),
            &Envelope::from_pcm(&system),
            0,
            None,
        );
        assert_eq!(ignored_offset.segments.len(), 4);
    }

    #[test]
    fn a_greeting_said_together_with_the_others_is_no_leak() {
        // The user is 6 dB quieter than the others; a leak is 26 dB quieter.
        for (level, leak) in [(0.05, false), (0.005, true)] {
            let mut live = LiveCrosstalk::default();
            live.push_system(&pcm(4_000, &[(1_000, 1_800, 0.1)]), 0);
            live.push_mic(&pcm(4_000, &[(1_100, 1_900, level)]), 0);
            assert_eq!(live.is_leak(1_100, 1_900, 0), leak, "{level}");
        }
    }

    #[test]
    fn a_delayed_leak_is_found_at_the_very_start_of_a_recording() {
        let said = [(0, 700), (1_000, 1_600), (2_000, 3_500)];
        // The sound needs 300 ms to the microphone, which started `earlier` ms before the system.
        for earlier in [0, 100, 300] {
            let system = pcm(6_000, &said.map(|(from, to)| (from, to, 0.1)));
            let heard = said.map(|(from, to)| (from + 300 + earlier, to + 300 + earlier, 0.003));
            let own = [(300, 1_400), (1_700, 2_100), (2_900, 3_300)]
                .map(|(from, to)| (from + earlier, to + earlier, 0.003));
            for (mic, leak) in [(heard, true), (own, false)] {
                let mut live = LiveCrosstalk::default();
                live.push_mic(&pcm(6_000, &mic), 0);
                live.push_system(&system, 0);
                let (from, to) = (300 + earlier as u64, 1_900 + earlier as u64);
                assert_eq!(live.is_leak(from, to, -(earlier as i64)), leak, "{earlier}");
            }
        }
    }
}
