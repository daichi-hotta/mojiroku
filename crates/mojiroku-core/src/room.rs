//! Several people at one microphone in an online meeting (ADR-0085). The microphone's track is told
//! apart by voice like the track of the others. The loudest voice is the user, and the others in the room
//! become speakers of their own.

use std::collections::BTreeMap;
use std::path::Path;

use crate::crosstalk::{is_heard_from_the_others, Envelope};
use crate::diarization::{DiarizationResult, SpeakerTurn};
use crate::lang::Lang;
use crate::merge::SELF_SPEAKER_ID;
use crate::schemas::{Speaker, Transcript};
use crate::Result;

/// A voice that is quieter on the microphone than on the system track in more than this part of its time
/// comes from the loudspeakers. Measured: at least 0.68 for those voices, at most 0.12 for the user.
const LEAKED_SHARE: f64 = 0.4;
/// Shorter voices are a cough, a door or one mistaken word. Measured: up to 3 seconds next to one person.
const SHORTEST_VOICE_MS: u64 = 10_000;

/// Who sits at the microphone, when that is more than the user. The turns have the times of the
/// microphone's track. The user is [`SELF_SPEAKER_ID`] in them and has no speaker and no voiceprint here.
#[derive(Debug, Clone)]
pub struct Room(DiarizationResult);

/// The two tracks of a meeting. `mic_offset_ms` is how much later the microphone's track began.
#[derive(Debug, Clone, Copy)]
pub struct Tracks<'a> {
    pub mic: &'a Path,
    pub system: &'a Path,
    pub mic_offset_ms: i64,
}

/// Whether the label is one of [`Room::speakers`]: the lines of such a speaker come from the microphone.
pub fn is_room_label(label: &str) -> bool {
    label.starts_with("同席者") || label.starts_with("In-room ")
}

/// Whether finding the speakers again found no `turns` where there were speakers before, so that they would
/// be erased. A meeting can have speakers in the room and nobody who talks on the other side.
pub fn nobody_is_found_again(old: &[Speaker], turns: &[SpeakerTurn], room: Option<&Room>) -> bool {
    turns.is_empty()
        && old
            .iter()
            .filter(|speaker| speaker.id != SELF_SPEAKER_ID)
            .any(|speaker| room.is_none() || !is_room_label(&speaker.label))
}

impl Room {
    /// Tell the voices of the microphone's track apart with `diarize`. `None` when there is only the user.
    /// `people_online` is the number of speakers on the other side, whose numbers come first.
    pub fn at_the_microphone(
        tracks: Tracks<'_>,
        people_online: usize,
        lang: Lang,
        diarize: impl FnOnce(&[f32]) -> Result<DiarizationResult>,
    ) -> Result<Option<Self>> {
        let (voices, mic) = {
            let pcm = crate::audio::decode_to_pcm16k_mono(tracks.mic)?;
            (diarize(&pcm)?, Envelope::from_pcm(&pcm))
        };
        crate::cancel::check()?;
        // Usually the user is alone, and the other track need not be read again.
        if voices_that_talk(&voices.turns).len() < 2 {
            return Ok(None);
        }
        let system = Envelope::from_pcm(&crate::audio::decode_to_pcm16k_mono(tracks.system)?);
        Ok(Self::of(
            voices,
            &mic,
            &system,
            tracks.mic_offset_ms,
            people_online,
            lang,
        ))
    }

    fn of(
        mut voices: DiarizationResult,
        mic: &Envelope,
        system: &Envelope,
        mic_offset_ms: i64,
        people_online: usize,
        lang: Lang,
    ) -> Option<Self> {
        let mut people: Vec<(String, f32)> = Vec::new();
        for id in voices_that_talk(&voices.turns) {
            let steps = voices.turns.iter().filter(|t| t.speaker_id == id);
            let steps: Vec<(f32, bool)> = steps
                .flat_map(|t| steps_of(t, mic, system, mic_offset_ms))
                .collect();
            let leaked = steps.iter().filter(|(_, leaked)| *leaked).count();
            if leaked as f64 > LEAKED_SHARE * steps.len() as f64 {
                continue;
            }
            let mut levels: Vec<f32> = steps.into_iter().map(|(level, _)| level).collect();
            levels.sort_unstable_by(f32::total_cmp);
            if let Some(level) = levels.get(levels.len() * 3 / 4) {
                people.push((id, *level));
            }
        }
        // The Mac stands in front of the user.
        let user = people.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0.clone();
        let others = people.iter().map(|(id, _)| id).filter(|id| **id != user);
        let mut ids: BTreeMap<String, String> = others
            .enumerate()
            .map(|(n, id)| (id.clone(), format!("S{}", people_online + n + 1)))
            .collect();
        if ids.is_empty() {
            return None;
        }
        let speakers = (0..ids.len()).map(|n| speaker(people_online + n + 1, lang));
        voices.speakers = speakers.collect();
        voices.embeddings.retain_mut(|voice| {
            let id = ids.get(&voice.speaker_id);
            voice.speaker_id = id.cloned().unwrap_or_default();
            id.is_some()
        });
        ids.insert(user, SELF_SPEAKER_ID.into());
        voices.turns.retain_mut(|turn| {
            let id = ids.get(&turn.speaker_id);
            turn.speaker_id = id.cloned().unwrap_or_default();
            id.is_some()
        });
        Some(Self(voices))
    }

    /// Give the lines of the microphone's track their speakers. A line in which nobody was found stays
    /// without one, which is the user in [`crate::merge::merge_tracks`].
    pub fn assign(&self, mic: &mut Transcript) {
        crate::merge::assign_speakers(mic, &self.0);
    }

    pub fn turns(&self) -> &[SpeakerTurn] {
        &self.0.turns
    }

    /// The people in the room besides the user.
    pub fn speakers(&self) -> &[Speaker] {
        &self.0.speakers
    }

    pub fn embeddings(&self) -> &[crate::diarization::SpeakerEmbedding] {
        &self.0.embeddings
    }
}

fn speaker(number: usize, lang: Lang) -> Speaker {
    Speaker {
        id: format!("S{number}"),
        label: match lang {
            Lang::Ja => format!("同席者{number}"),
            Lang::En => format!("In-room {number}"),
        },
        display_name: None,
    }
}

/// The voices that talk long enough to be a person, in the order in which they begin.
fn voices_that_talk(turns: &[SpeakerTurn]) -> Vec<String> {
    let mut voices: Vec<(&str, u64)> = Vec::new();
    for turn in turns {
        let ms = turn.end_ms.saturating_sub(turn.start_ms);
        match voices.iter_mut().find(|(id, _)| *id == turn.speaker_id) {
            Some((_, sum)) => *sum += ms,
            None => voices.push((&turn.speaker_id, ms)),
        }
    }
    voices.retain(|(_, ms)| *ms >= SHORTEST_VOICE_MS);
    voices.into_iter().map(|(id, _)| id.to_string()).collect()
}

/// The level of the microphone in steps of 200 ms, and whether the step is a leak from the loudspeakers.
fn steps_of<'a>(
    turn: &SpeakerTurn,
    mic: &'a Envelope,
    system: &'a Envelope,
    mic_offset_ms: i64,
) -> impl Iterator<Item = (f32, bool)> + 'a {
    (turn.start_ms as i64..turn.end_ms as i64)
        .step_by(200)
        .filter_map(move |at| {
            let level = mic.dbfs(at, at + 200)?;
            let other = system.dbfs(at + mic_offset_ms, at + mic_offset_ms + 200);
            Some((
                level,
                other.is_some_and(|other| is_heard_from_the_others(level, other)),
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diarization::SpeakerEmbedding;
    use crate::merge::{merge_tracks, reassign_meeting_speakers};
    use crate::schemas::Segment;

    const SECONDS: usize = 60;

    /// Audio with a voice of each loudness from one second to another.
    fn track(voices: &[(usize, usize, f32)]) -> Envelope {
        let mut pcm = vec![0.0003; SECONDS * 16_000];
        for &(from, to, amplitude) in voices {
            pcm[from * 16_000..to * 16_000].fill(amplitude);
        }
        Envelope::from_pcm(&pcm)
    }

    fn voices(turns: &[(&str, u64, u64)]) -> DiarizationResult {
        let turn = |&(id, from, to): &(&str, u64, u64)| SpeakerTurn {
            start_ms: from * 1_000,
            end_ms: to * 1_000,
            speaker_id: id.into(),
        };
        let voiceprint = |id: &str| SpeakerEmbedding {
            speaker_id: id.into(),
            vector: vec![1.0],
            duration_ms: 10_000,
        };
        DiarizationResult {
            turns: turns.iter().map(turn).collect(),
            embeddings: ["S1", "S2", "S3"].map(voiceprint).to_vec(),
            ..Default::default()
        }
    }

    fn line(from: u64, to: u64, id: Option<&str>) -> Segment {
        Segment {
            idx: 0,
            start_ms: from * 1_000,
            end_ms: to * 1_000,
            text: "はい。".into(),
            speaker_id: id.map(str::to_string),
        }
    }

    fn transcript(segments: Vec<Segment>) -> Transcript {
        Transcript {
            language: None,
            segments,
        }
    }

    fn ids(t: &Transcript) -> Vec<&str> {
        let id = |s: &'_ Segment| s.speaker_id.clone().unwrap_or_default();
        let known = ["self", "S1", "S2", "S3", ""];
        t.segments
            .iter()
            .map(|s| *known.iter().find(|k| **k == id(s)).unwrap())
            .collect()
    }

    /// A colleague begins, 6 dB quieter than the user, and the others come from the loudspeakers.
    fn two_in_a_room() -> Room {
        let mic = track(&[(0, 12, 0.03), (12, 30, 0.06), (30, 50, 0.004)]);
        let system = track(&[(30, 50, 0.06)]);
        let voices = voices(&[("S1", 0, 12), ("S2", 12, 30), ("S3", 30, 50)]);
        Room::of(voices, &mic, &system, 0, 1, Lang::Ja).unwrap()
    }

    #[test]
    fn a_colleague_in_the_room_gets_a_speaker_and_the_loudest_is_the_user() {
        let room = two_in_a_room();
        let people: Vec<_> = room
            .speakers()
            .iter()
            .map(|s| (s.id.as_str(), s.label.as_str()))
            .collect();
        assert_eq!(people, [("S2", "同席者2")]);
        assert!(is_room_label(&room.speakers()[0].label));
        assert_eq!(room.embeddings().len(), 1);
        assert_eq!(room.embeddings()[0].speaker_id, "S2");

        let mut mic = transcript(vec![
            line(1, 5, None),
            line(13, 20, None),
            line(55, 56, None),
        ]);
        room.assign(&mut mic);
        let system = transcript(vec![line(31, 40, Some("S1"))]);
        let (all, _) = merge_tracks(mic, system, Vec::new(), Lang::Ja, 0);
        assert_eq!(ids(&all), ["S2", "self", "S1", "self"]);
    }

    #[test]
    fn a_user_who_is_alone_stays_the_only_one() {
        let mic = track(&[(0, 30, 0.06), (30, 50, 0.004), (50, 53, 0.06)]);
        let system = track(&[(30, 50, 0.06)]);
        // The others from the loudspeakers, and one word taken for somebody else.
        let found = voices(&[("S1", 0, 30), ("S2", 30, 50), ("S3", 50, 53)]);
        assert!(Room::of(found, &mic, &system, 0, 1, Lang::Ja).is_none());
        // The same with a microphone that began 5 seconds after the other track.
        let system = track(&[(35, 55, 0.06)]);
        let found = voices(&[("S1", 0, 30), ("S2", 30, 50)]);
        assert!(Room::of(found, &mic, &system, 5_000, 1, Lang::Ja).is_none());
    }

    #[test]
    fn finding_the_speakers_again_keeps_the_lines_of_each_track() {
        let online = DiarizationResult {
            speakers: vec![speaker(1, Lang::Ja)],
            ..voices(&[("S1", 0, 60)])
        };
        let lines = || {
            transcript(vec![
                line(1, 5, Some("S2")),
                line(13, 20, Some("self")),
                line(31, 40, Some("S1")),
            ])
        };
        let named = Speaker {
            display_name: Some("田中".into()),
            ..speaker(2, Lang::Ja)
        };
        let room = two_in_a_room();
        let mut t = lines();
        let people = reassign_meeting_speakers(
            &mut t,
            &online,
            Some(&room),
            0,
            std::slice::from_ref(&named),
            Lang::Ja,
        );
        assert_eq!(ids(&t), ["S2", "self", "S1"]);
        let labels: Vec<_> = people.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["あなた", "相手1", "同席者2"]);
        // Nobody else at the microphone any more.
        let mut t = lines();
        reassign_meeting_speakers(&mut t, &online, None, 0, &[named], Lang::Ja);
        assert_eq!(ids(&t), ["self", "self", "S1"]);
    }
    #[test]
    fn speakers_stay_when_nobody_is_found_again() {
        let room = two_in_a_room();
        let online = Speaker {
            label: "相手1".into(),
            ..speaker(1, Lang::Ja)
        };
        let colleague = speaker(2, Lang::Ja);
        let turns = voices(&[("S1", 0, 60)]).turns;
        // Nobody talked on the other side, before or now.
        let only_room = [colleague.clone()];
        assert!(!nobody_is_found_again(&only_room, &[], Some(&room)));
        assert!(nobody_is_found_again(&only_room, &[], None));
        // The people on the other side would be erased.
        let both = [online, colleague];
        assert!(nobody_is_found_again(&both, &[], Some(&room)));
        assert!(!nobody_is_found_again(&both, &turns, None));
    }
}
