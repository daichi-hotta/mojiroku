//! Several people at one microphone in an online meeting (ADR-0085). The microphone's track is told
//! apart by voice like the track of the others. The loudest voice is the user, and the others in the room
//! become speakers of their own.

use std::collections::BTreeMap;
use std::path::Path;

use crate::crosstalk::{Envelope, SYSTEM_ACTIVE_DBFS};
use crate::diarization::{DiarizationResult, SpeakerEmbedding, SpeakerTurn};
use crate::lang::Lang;
use crate::merge::SELF_SPEAKER_ID;
use crate::schemas::{Speaker, Transcript};
use crate::Result;

/// A voice during which the others talk in more than this part of its time comes from the loudspeakers,
/// however loud they are. Measured: at least 0.96 for those voices, at most 0.37 for people in the room.
const LEAKED_SHARE: f64 = 0.6;
/// Shorter voices are a cough, a door or one mistaken word. Measured: up to 3 seconds next to one person.
const SHORTEST_VOICE_MS: u64 = 10_000;

/// Who sits at the microphone. The turns have the times of the microphone's track. The user is
/// [`SELF_SPEAKER_ID`] in them and has no speaker and no voiceprint here. Empty when the user is alone.
#[derive(Debug, Clone, Default)]
pub struct Room {
    found: DiarizationResult,
    /// The new ids of the people of the last time, by their old ones.
    before: BTreeMap<String, String>,
}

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
/// be erased. A meeting can have speakers in the room and nobody who talks on the other side. `room` is
/// `None` when nobody could look at the microphone's track.
pub fn nobody_is_found_again(old: &[Speaker], turns: &[SpeakerTurn], room: Option<&Room>) -> bool {
    turns.is_empty()
        && old
            .iter()
            .filter(|speaker| speaker.id != SELF_SPEAKER_ID)
            .any(|speaker| match room {
                Some(room) if is_room_label(&speaker.label) => room.speakers().is_empty(),
                _ => true,
            })
}

impl Room {
    /// Tell the voices of the microphone's track apart with `diarize`.
    /// `people_online` is the number of speakers on the other side, whose numbers come first.
    pub fn at_the_microphone(
        tracks: Tracks<'_>,
        people_online: usize,
        lang: Lang,
        diarize: impl FnOnce(&[f32]) -> Result<DiarizationResult>,
    ) -> Result<Self> {
        let (voices, mic) = {
            let pcm = crate::audio::decode_to_pcm16k_mono(tracks.mic)?;
            (diarize(&pcm)?, Envelope::from_pcm(&pcm))
        };
        crate::cancel::check()?;
        // Usually the user is alone, and the other track need not be read again.
        if voices_that_talk(&voices.turns).len() < 2 {
            return Ok(Self::default());
        }
        let system =
            Envelope::from_system_pcm(&crate::audio::decode_to_pcm16k_mono(tracks.system)?);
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
    ) -> Self {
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
            // The loudspeakers can be louder than the person.
            let alone = steps.iter().filter(|(_, others)| !others);
            let mut levels: Vec<f32> = alone.map(|(level, _)| *level).collect();
            levels.sort_unstable_by(f32::total_cmp);
            if let Some(level) = levels.get(levels.len() * 3 / 4) {
                people.push((id, *level));
            }
        }
        // The Mac stands in front of the user.
        let loudest = people.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        let user = match loudest {
            Some((user, _)) if people.len() > 1 => user.clone(),
            _ => return Self::default(),
        };
        let others = people.iter().map(|(id, _)| id).filter(|id| **id != user);
        let mut ids: BTreeMap<String, String> = others
            .enumerate()
            .map(|(n, id)| (id.clone(), format!("S{}", people_online + n + 1)))
            .collect();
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
        Self {
            found: voices,
            before: BTreeMap::new(),
        }
    }

    /// The people of the last time, for when nobody could look at the microphone's track again. Every line
    /// stays with its person. They keep their names and voiceprints, and get the numbers after `people_online`.
    /// `old_speakers` has nobody made by hand, because the store keeps those with their corrected lines.
    pub fn as_before(
        old_speakers: &[Speaker],
        old_voices: &[SpeakerEmbedding],
        people_online: usize,
        lang: Lang,
    ) -> Self {
        let mut room = Self::default();
        let others = old_speakers.iter().filter(|s| is_room_label(&s.label));
        for (n, old) in others.enumerate() {
            let new = Speaker {
                display_name: old.display_name.clone(),
                ..speaker(people_online + n + 1, lang)
            };
            let voice = old_voices.iter().find(|v| v.speaker_id == old.id);
            let voice = voice.map(|voice| SpeakerEmbedding {
                speaker_id: new.id.clone(),
                ..voice.clone()
            });
            room.found.embeddings.extend(voice);
            room.before.insert(old.id.clone(), new.id.clone());
            room.found.speakers.push(new);
        }
        room
    }

    /// Whom somebody at the microphone was before [`Room::as_before`].
    pub fn before(&self, old_id: Option<&str>) -> Option<&str> {
        self.before.get(old_id?).map(String::as_str)
    }

    /// Give the lines of the microphone's track their speakers. A line in which nobody was found stays
    /// without one, which is the user in [`crate::merge::merge_tracks`].
    pub fn assign(&self, mic: &mut Transcript) {
        crate::merge::assign_speakers(mic, &self.found);
    }

    pub fn turns(&self) -> &[SpeakerTurn] {
        &self.found.turns
    }

    /// The people in the room besides the user.
    pub fn speakers(&self) -> &[Speaker] {
        &self.found.speakers
    }

    pub fn embeddings(&self) -> &[SpeakerEmbedding] {
        &self.found.embeddings
    }
}

/// The person at the microphone with this number.
pub(crate) fn speaker(number: usize, lang: Lang) -> Speaker {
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

/// The level of the microphone in steps of 200 ms, and whether the others talk then.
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
            Some((level, other.is_some_and(|other| other > SYSTEM_ACTIVE_DBFS)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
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
        Room::of(voices, &mic, &system, 0, 1, Lang::Ja)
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
    fn loudspeakers_do_not_make_a_quiet_colleague_the_user() {
        // The others talk louder than anybody in the room, in a third of the colleague's time.
        let mic = track(&[(0, 12, 0.03), (12, 18, 0.2), (18, 40, 0.06)]);
        let system = track(&[(12, 18, 0.06)]);
        let found = voices(&[("S1", 0, 18), ("S2", 18, 40)]);
        let room = Room::of(found, &mic, &system, 0, 1, Lang::Ja);
        assert_eq!(room.turns()[0].speaker_id, "S2");
        assert_eq!(room.turns()[1].speaker_id, SELF_SPEAKER_ID);
    }

    #[test]
    fn a_user_who_is_alone_stays_the_only_one() {
        let mic = track(&[(0, 30, 0.06), (30, 50, 0.004), (50, 53, 0.06)]);
        let system = track(&[(30, 50, 0.06)]);
        // The others from the loudspeakers, and one word taken for somebody else.
        let found = voices(&[("S1", 0, 30), ("S2", 30, 50), ("S3", 50, 53)]);
        let room = Room::of(found, &mic, &system, 0, 1, Lang::Ja);
        assert!(room.speakers().is_empty() && room.turns().is_empty());
        // Loudspeakers that are louder than the user, and than the others are in the call.
        let loud = track(&[(0, 30, 0.06), (30, 50, 0.2)]);
        let found = voices(&[("S1", 0, 30), ("S2", 30, 50)]);
        let room = Room::of(found, &loud, &system, 0, 1, Lang::Ja);
        assert!(room.speakers().is_empty());
        // The same with a microphone that began 5 seconds after the other track.
        let system = track(&[(35, 55, 0.06)]);
        let found = voices(&[("S1", 0, 30), ("S2", 30, 50)]);
        let room = Room::of(found, &mic, &system, 5_000, 1, Lang::Ja);
        assert!(room.speakers().is_empty());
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
            &room,
            0,
            std::slice::from_ref(&named),
            Lang::Ja,
        );
        assert_eq!(ids(&t), ["S2", "self", "S1"]);
        let labels: Vec<_> = people.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["あなた", "相手1", "同席者2"]);
        // Nobody else at the microphone any more.
        let mut t = lines();
        let alone = Room::default();
        let old = std::slice::from_ref(&named);
        reassign_meeting_speakers(&mut t, &online, &alone, 0, old, Lang::Ja);
        assert_eq!(ids(&t), ["self", "self", "S1"]);
    }

    #[test]
    fn people_in_the_room_stay_when_nobody_can_look_again() {
        let named = Speaker {
            display_name: Some("田中".into()),
            ..speaker(2, Lang::Ja)
        };
        // The microphone began 2 seconds later, and there are two people online now.
        let mut t = transcript(vec![
            line(3, 17, Some("S2")),
            line(7, 9, Some("self")),
            line(8, 40, Some("S1")),
        ]);
        let old_voices = [SpeakerEmbedding {
            speaker_id: "S2".into(),
            vector: vec![0.5],
            duration_ms: 4_000,
        }];
        let old = std::slice::from_ref(&named);
        let room = Room::as_before(old, &old_voices, 2, Lang::Ja);
        let online = DiarizationResult {
            speakers: vec![speaker(1, Lang::Ja), speaker(2, Lang::Ja)],
            ..voices(&[("S2", 0, 60)])
        };
        let people = reassign_meeting_speakers(&mut t, &online, &room, 2_000, old, Lang::Ja);
        assert_eq!(ids(&t), ["S3", "self", "S2"]);
        let colleague = people.last().unwrap();
        assert_eq!(colleague.label, "同席者3");
        assert_eq!(colleague.display_name.as_deref(), Some("田中"));
        assert_eq!(room.embeddings()[0].speaker_id, "S3");
        assert_eq!(room.embeddings()[0].vector, [0.5]);
        assert_eq!(room.embeddings()[0].duration_ms, 4_000);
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
        let alone = Room::default();
        assert!(nobody_is_found_again(&only_room, &[], Some(&alone)));
        // The people on the other side would be erased.
        let both = [online, colleague];
        assert!(nobody_is_found_again(&both, &[], Some(&room)));
        assert!(!nobody_is_found_again(&both, &turns, None));
    }
}
