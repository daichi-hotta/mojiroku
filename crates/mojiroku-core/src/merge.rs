//! Map speaker turns onto transcription segments.
//!
//! Use original timestamps for both streams (ADR-0008/0009).

use std::collections::HashSet;

use crate::diarization::{DiarizationResult, SpeakerTurn};
use crate::lang::Lang;
use crate::schemas::{Segment, Speaker, Transcript};
use crate::stt::helper::sentence_ends;

/// Overlap duration of two half-open intervals.
fn overlap_ms(a0: u64, a1: u64, b0: u64, b1: u64) -> u64 {
    let lo = a0.max(b0);
    let hi = a1.min(b1);
    hi.saturating_sub(lo)
}

/// A sentence is clearly somebody's when they speak longer in it than anybody else by this part of
/// the time in which there is speech. Measured, see `eval/diarization/README.md`.
const CLEAR_SHARE: f64 = 0.2;
/// The times of a sentence are estimates, so with less than this part of its speech nobody speaks in it.
const SPEAKS_SHARE: f64 = 0.2;
/// A turn that mostly lies outside the line and reaches less than this into it says nothing there.
const EDGE_MS: u64 = 500;

/// Give each segment the speaker who speaks longest in it. Whisper now and then puts a question and
/// its answer on one line. Such a line becomes several, cut where the speaker changes between two
/// sentences (ADR-0083).
pub fn assign_speakers(transcript: &mut Transcript, diar: &DiarizationResult) {
    if diar.turns.is_empty() {
        return;
    }
    let segments = std::mem::take(&mut transcript.segments);
    transcript.segments = segments
        .into_iter()
        .flat_map(|seg| by_speaker(seg, diar))
        .collect();
}

/// The segment, cut into the parts of its speakers. A sentence without a clear speaker goes to the
/// one who speaks longest in the whole segment, when that one speaks in it at all.
fn by_speaker(mut seg: Segment, diar: &DiarizationResult) -> Vec<Segment> {
    let turns = turns_inside(&seg, &diar.turns, 0);
    let main = best_speaker(&seg, &diar.turns, 0).map(str::to_string);
    let mut parts: Vec<Segment> = Vec::new();
    for sentence in sentences(&seg, &speech_in(&seg, &turns)) {
        let mut times = speaking_times(&sentence, &turns, 0);
        times.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
        let second = times.get(1).map_or(0, |(_, ms)| *ms);
        let speech = speech_in(&sentence, &turns);
        let speech: u64 = speech.iter().map(|(start, end)| end - start).sum();
        let clear = speech as f64 * CLEAR_SHARE;
        let speaks = |id: &Option<String>| {
            let mut times = times.iter();
            times.any(|(t, ms)| {
                Some(*t) == id.as_deref() && *ms as f64 >= speech as f64 * SPEAKS_SHARE
            })
        };
        let speaker = match times.first() {
            Some((id, ms)) if (ms - second) as f64 >= clear || !speaks(&main) => {
                Some(id.to_string())
            }
            _ => main.clone(),
        };
        match parts.last_mut().filter(|last| last.speaker_id == speaker) {
            Some(last) => {
                last.end_ms = sentence.end_ms;
                last.text.push_str(&sentence.text);
            }
            None => parts.push(Segment {
                speaker_id: speaker,
                ..sentence
            }),
        }
    }
    if parts.len() < 2 {
        seg.speaker_id = main.or(seg.speaker_id);
        return vec![seg];
    }
    let last = parts.len() - 1;
    for (n, part) in parts.iter_mut().enumerate() {
        part.text = part.text.trim().to_string();
        // An answer after a pause begins with the turn of its speaker.
        let own = |t: &&SpeakerTurn| Some(&t.speaker_id) == part.speaker_id.as_ref();
        let own: Vec<_> = turns.iter().filter(own).cloned().collect();
        let spans = speech_in(part, &own);
        if let (Some(&(start, _)), Some(&(_, end))) = (spans.first(), spans.last()) {
            part.start_ms = if n == 0 { part.start_ms } else { start };
            part.end_ms = if n == last { part.end_ms } else { end };
        }
    }
    parts
}

/// Where a sentence ends for sure, and the end of the text. [`sentence_ends`] also has the dot of "Dr. Smith"
/// and the question mark in 「行けますか？」と聞いた.
pub(crate) fn sure_sentence_ends(text: &str) -> impl Iterator<Item = usize> + '_ {
    let sure = |end: &usize| is_sure_end(text.split_at(*end));
    let ends = sentence_ends(text).into_iter().filter(sure);
    ends.chain([text.len()])
}

const OPENING: [char; 6] = ['「', '『', '（', '(', '“', '"'];
const CLOSING: [char; 6] = ['」', '』', '）', ')', '”', '"'];

/// Words with と or って that begin a sentence.
const STARTS_WITH_TO: [&str; 18] = [
    "とても",
    "とっても",
    "とんでも",
    "とっくに",
    "とりあえず",
    "とりま",
    "とくに",
    "ところ",
    "とにかく",
    "ともかく",
    "とはいえ",
    "ということは",
    "ということで、",
    "というわけで、",
    "といっても",
    "とすると",
    "となると",
    "ってことは",
];

/// Whether the text begins with a 「と」 or 「って」 that quotes what stands before it.
fn quotes(next: &str) -> bool {
    // 「行けますか？」と聞いた, and not 「どうでしたか？とても良かった」.
    ["と", "って"].iter().any(|word| next.starts_with(word))
        && !STARTS_WITH_TO.iter().any(|word| {
            let rest = next.strip_prefix(word);
            // 「といっても、」 and not 「といってもらう」 or 「といってもいい」.
            let asks =
                |rest: &str| *word == "といっても" && rest.starts_with(['ら', 'い', 'よ', 'お']);
            rest.is_some_and(|rest| !asks(rest))
        })
}

/// Whether a sentence ends between the two. `before` has to end with its mark. When in doubt it does not.
pub(crate) fn is_sure_end((before, after): (&str, &str)) -> bool {
    let sentence = before.trim_end_matches(CLOSING);
    let next = after.trim_start();
    let quotes = quotes(next);
    let ends_with_quotation = sentence.len() < before.len();
    // "Yahoo!ニュース".
    let in_name = sentence.ends_with('!')
        && sentence[..sentence.len() - 1].ends_with(|c: char| c.is_ascii_alphanumeric())
        && after.starts_with(char::is_alphanumeric);
    let goes_on = quotes
        || in_name
        || next.starts_with(char::is_lowercase)
        || ends_with_quotation && !next.is_empty() && !next.starts_with(OPENING);
    !goes_on && !in_quotation(before, after) && !ends_with_abbreviation(sentence, next)
}

/// Whether a quotation or a bracket is open here and closes later.
fn in_quotation(before: &str, after: &str) -> bool {
    OPENING.iter().zip(CLOSING).any(|(&open, close)| {
        let count = |c: char| before.matches(c).count();
        let is_open = match open == close {
            true => count(open) % 2 == 1,
            false => count(open) > count(close),
        };
        is_open && after.contains(close)
    })
}

/// "Well...", or a dot that belongs to the word, as in "Dr. Smith", "J. Smith", "3 p.m." and "No. 3".
fn ends_with_abbreviation(sentence: &str, next: &str) -> bool {
    const ABBREVIATIONS: [&str; 12] = [
        "st", "jr", "sr", "vs", "etc", "inc", "ltd", "co", "corp", "dept", "approx", "ph.d",
    ];
    let Some(word) = word_before_dot(sentence) else {
        return false;
    };
    // "So do I." ends one.
    let is_letter = |part: &str| matches!(part.as_bytes(), [b'a'..=b'z']) && word != "i";
    word.ends_with('.')
        || word.split('.').all(is_letter)
        || ABBREVIATIONS.contains(&word.as_str())
        || needs_next_word(sentence, next)
}

/// Whether the text ends with a title such as "Dr.", or with "No." before a number. Other abbreviations,
/// such as "p.m.", can also be the last word of a sentence.
pub(crate) fn needs_next_word(text: &str, next: &str) -> bool {
    const TITLES: [&str; 5] = ["dr", "mr", "mrs", "ms", "prof"];
    const BEFORE_NUMBERS: [&str; 12] = [
        "no", "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sept", "oct", "nov", "dec",
    ];
    word_before_dot(text).is_some_and(|word| {
        // "20 ms." is no title.
        let is_name = text[text.len() - 1 - word.len()..].starts_with(char::is_uppercase);
        is_name && TITLES.contains(&word.as_str())
            || BEFORE_NUMBERS.contains(&word.as_str()) && next.starts_with(char::is_numeric)
    })
}

fn word_before_dot(text: &str) -> Option<String> {
    let text = text.strip_suffix('.')?;
    // The word can follow Japanese text without a space.
    let in_word = |c: char| c.is_ascii_alphanumeric() || c == '.';
    Some(text[text.trim_end_matches(in_word).len()..].to_ascii_lowercase())
}

/// The sentences of a segment. Together they are its whole text. Whisper gives no times inside a segment,
/// so those of the sentences follow from their lengths, spread over the time with `speech`: a line can
/// hold a long pause, and often lasts until the next one begins.
pub(crate) fn sentences(seg: &Segment, speech: &[(u64, u64)]) -> Vec<Segment> {
    let spoken = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).count() as u64;
    let all = spoken(&seg.text);
    let whole = [(seg.start_ms, seg.end_ms.max(seg.start_ms))];
    let speech = if speech.is_empty() { &whole } else { speech };
    let speech_ms: u64 = speech.iter().map(|(start, end)| end - start).sum();
    // When a part of the text is said: at the end of a turn, or at the start of the next one.
    let at = |said: u64, begins: bool| {
        let mut ms = speech_ms * said / all;
        for &(start, end) in speech {
            if ms < end - start || ms == end - start && !begins {
                return start + ms;
            }
            ms -= end - start;
        }
        seg.end_ms
    };
    let mut from = 0;
    let mut said = 0;
    let mut list: Vec<Segment> = Vec::new();
    for end in sure_sentence_ends(&seg.text) {
        let text = &seg.text[from..end];
        // "..." or a space has no words: it stays with the next sentence, or with the last one.
        if spoken(text) == 0 {
            continue;
        }
        list.push(Segment {
            start_ms: at(said, true),
            end_ms: at(said + spoken(text), false),
            text: text.to_string(),
            ..seg.clone()
        });
        said += spoken(text);
        from = end;
    }
    if let Some(first) = list.first_mut() {
        first.start_ms = seg.start_ms;
    }
    if let Some(last) = list.last_mut() {
        last.end_ms = seg.end_ms;
        last.text.push_str(&seg.text[from..]);
    }
    list
}

/// Re-run on a single-track recording (Issue #102): every segment is assigned from scratch,
/// so labels from an older diarization never survive. Unlike [`assign_speakers`], a segment
/// with no overlapping turn becomes unassigned.
pub fn reassign_speakers(transcript: &mut Transcript, diar: &DiarizationResult) {
    for seg in &mut transcript.segments {
        seg.speaker_id = best_speaker(seg, &diar.turns, 0).map(str::to_string);
    }
}

/// The turns that do more than touch the segment, and those of anybody who speaks longer in it with all
/// their turns. All of them when all only touch it, or when somebody who does speaks clearly longer in it
/// than the others.
fn turns_inside(seg: &Segment, turns: &[SpeakerTurn], shift_ms: u64) -> Vec<SpeakerTurn> {
    let times = speaking_times(seg, turns, shift_ms);
    let speaks = |id: &str| times.iter().any(|(t, ms)| *t == id && *ms >= EDGE_MS);
    let inside = |t: &&SpeakerTurn| {
        let (start, end) = (t.start_ms + shift_ms, t.end_ms + shift_ms);
        let ms = overlap_ms(seg.start_ms, seg.end_ms, start, end);
        let half_of = |start: u64, end: u64| ms * 2 >= end.saturating_sub(start);
        ms > 0
            && (speaks(&t.speaker_id) || half_of(start, end) || half_of(seg.start_ms, seg.end_ms))
    };
    let inside: Vec<_> = turns.iter().filter(inside).cloned().collect();
    let longest = |times: &[(&str, u64)]| times.iter().map(|(_, ms)| *ms).max().unwrap_or(0);
    let left = longest(&speaking_times(seg, &inside, shift_ms));
    match left * 3 < longest(&times) * 2 || inside.is_empty() {
        true => turns.to_vec(),
        false => inside,
    }
}

/// The speaker who speaks longest in the segment, in one turn or in several.
fn best_speaker<'a>(seg: &Segment, turns: &'a [SpeakerTurn], shift_ms: u64) -> Option<&'a str> {
    let inside = turns_inside(seg, turns, shift_ms);
    let times = speaking_times(seg, &inside, shift_ms);
    // The first of two equal ones.
    let (longest, _) = times.iter().rev().max_by_key(|(_, ms)| *ms)?;
    let turn = turns.iter().find(|t| t.speaker_id == *longest)?;
    Some(&turn.speaker_id)
}

/// When anybody speaks in the segment, in order and without overlaps.
fn speech_in(seg: &Segment, turns: &[SpeakerTurn]) -> Vec<(u64, u64)> {
    let mut turns: Vec<(u64, u64)> = turns.iter().map(|t| (t.start_ms, t.end_ms)).collect();
    turns.sort_unstable();
    let mut spans: Vec<(u64, u64)> = Vec::new();
    for (start, end) in turns {
        let start = start.max(seg.start_ms);
        let end = end.min(seg.end_ms);
        match spans.last_mut() {
            _ if start >= end => {}
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => spans.push((start, end)),
        }
    }
    spans
}

/// How long each speaker speaks in the segment, in the order of their turns.
fn speaking_times<'a>(
    seg: &Segment,
    turns: &'a [SpeakerTurn],
    shift_ms: u64,
) -> Vec<(&'a str, u64)> {
    let mut times: Vec<(&str, u64)> = Vec::new();
    for turn in turns {
        let (start, end) = (turn.start_ms + shift_ms, turn.end_ms + shift_ms);
        let ms = overlap_ms(seg.start_ms, seg.end_ms, start, end);
        if ms == 0 {
            continue;
        }
        match times.iter_mut().find(|(id, _)| *id == turn.speaker_id) {
            Some((_, sum)) => *sum += ms,
            None => times.push((turn.speaker_id.as_str(), ms)),
        }
    }
    times
}

/// Re-diarize a saved meeting (Issue #102): `diar` comes from the system (remote) track
/// only. Every segment is reassigned from scratch, so fragments from an older diarization do not
/// survive: the mic segments to the people in the `room`, or else to [`SELF_SPEAKER_ID`]. A mic segment
/// is one whose speaker in `old_speakers` is the user or somebody in the room.
///
/// `mic_offset_ms` is the one with which [`merge_tracks`] put the tracks together. Returns the speaker
/// list in the same shape: the user first if any mic segment exists, followed by numbered remote
/// guests and the others in the room.
pub fn reassign_meeting_speakers(
    transcript: &mut Transcript,
    diar: &DiarizationResult,
    room: &crate::room::Room,
    mic_offset_ms: i64,
    old_speakers: &[Speaker],
    lang: Lang,
) -> Vec<Speaker> {
    let (mic_shift, system_shift) = track_shifts_ms(mic_offset_ms);
    let at_the_mic: HashSet<&str> = old_speakers
        .iter()
        .filter(|s| s.id == SELF_SPEAKER_ID || crate::room::is_room_label(&s.label))
        .map(|s| s.id.as_str())
        .chain([SELF_SPEAKER_ID])
        .collect();
    let mut has_self = false;
    for seg in &mut transcript.segments {
        let from_mic = matches!(&seg.speaker_id, Some(id) if at_the_mic.contains(id.as_str()));
        seg.speaker_id = if from_mic {
            has_self = true;
            let who = room.before(seg.speaker_id.as_deref());
            let who = who.or_else(|| best_speaker(seg, room.turns(), mic_shift));
            Some(who.unwrap_or(SELF_SPEAKER_ID).to_string())
        } else {
            best_speaker(seg, &diar.turns, system_shift).map(str::to_string)
        };
    }
    let mut speakers = Vec::with_capacity(diar.speakers.len() + 1);
    if has_self {
        let user = old_speakers.iter().find(|s| s.id == SELF_SPEAKER_ID);
        speakers.push(user.cloned().unwrap_or_else(|| self_speaker_for(lang)));
    }
    speakers.extend(
        diar.speakers
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, s)| guest_speaker(s, i, lang)),
    );
    speakers.extend_from_slice(room.speakers());
    speakers
}

fn self_speaker_for(lang: Lang) -> Speaker {
    Speaker {
        id: SELF_SPEAKER_ID.to_string(),
        label: match lang {
            Lang::Ja => "あなた",
            Lang::En => "You",
        }
        .to_string(),
        display_name: None,
    }
}

pub(crate) fn guest_speaker(mut s: Speaker, i: usize, lang: Lang) -> Speaker {
    s.label = match lang {
        Lang::Ja => format!("相手{}", i + 1),
        Lang::En => format!("Guest {}", i + 1),
    };
    s
}

/// Reserved microphone speaker ID for dual-track meetings.
pub const SELF_SPEAKER_ID: &str = "self";

/// Combine dual meeting tracks (ADR-0017).
///
/// A mic line without a speaker is the user's, self. The others at the microphone have theirs already
/// (`crate::room`), and the caller adds them to the list of speakers.
///
/// Each track starts its own clock. Timing differences can reorder nearby turns across tracks but
/// cannot change their source.
///
/// Update (Issue #65): the start offset δ is now corrected. `mic_offset_ms` is how much
/// later the mic track started than the system track (negative = earlier), measured at
/// capture time and stored on the recording. The later-starting track is shifted forward
/// before the sort so both share one clock. A reply with a gap shorter than δ used to sort
/// before the utterance it answered. Clock drift is still uncorrected.
pub fn merge_tracks(
    mic: Transcript,
    system: Transcript,
    system_speakers: Vec<Speaker>,
    lang: Lang,
    mic_offset_ms: i64,
) -> (Transcript, Vec<Speaker>) {
    let mic_has_speech = !mic.segments.is_empty();
    let (mic_shift, system_shift) = track_shifts_ms(mic_offset_ms);
    let mic = shift_transcript(mic, mic_shift);
    let system = shift_transcript(system, system_shift);

    let mut segments: Vec<Segment> = Vec::with_capacity(mic.segments.len() + system.segments.len());
    for mut s in mic.segments {
        s.speaker_id
            .get_or_insert_with(|| SELF_SPEAKER_ID.to_string());
        segments.push(s);
    }
    // Keep system speaker IDs from diarization.
    segments.extend(system.segments);
    // Stable sorting preserves mic-first order for equal starts.
    segments.sort_by_key(|s| s.start_ms);

    let language = mic.language.or(system.language);

    let mut speakers = Vec::with_capacity(system_speakers.len() + 1);
    if mic_has_speech {
        speakers.push(self_speaker_for(lang));
    }
    // Use numbered guest labels for remote speakers.
    for (i, s) in system_speakers.into_iter().enumerate() {
        speakers.push(guest_speaker(s, i, lang));
    }

    (Transcript { language, segments }, speakers)
}

/// How much later the times of the mic track and of the system track are in the recording, which
/// begins with the track that started first.
pub fn track_shifts_ms(mic_offset_ms: i64) -> (u64, u64) {
    let shift = mic_offset_ms.unsigned_abs();
    if mic_offset_ms >= 0 {
        (shift, 0)
    } else {
        (0, shift)
    }
}

/// Move every segment of `t` later by `by_ms` (both tracks keep their own durations).
fn shift_transcript(mut t: Transcript, by_ms: u64) -> Transcript {
    if by_ms > 0 {
        for s in &mut t.segments {
            s.start_ms += by_ms;
            s.end_ms += by_ms;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas::{Segment, Speaker, Transcript};

    fn seg(start_ms: u64, end_ms: u64) -> Segment {
        Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: "x".into(),
            speaker_id: None,
        }
    }
    fn turn(start_ms: u64, end_ms: u64, sid: &str) -> SpeakerTurn {
        SpeakerTurn {
            start_ms,
            end_ms,
            speaker_id: sid.into(),
        }
    }

    #[test]
    fn assigns_dominant_overlap_speaker() {
        let mut t = Transcript {
            language: None,
            // S1 dominates the first second, then another speaker takes over.
            segments: vec![seg(0, 1000), seg(1100, 2000)],
        };
        let diar = DiarizationResult {
            speakers: vec![],
            turns: vec![turn(0, 1050, "S1"), turn(1050, 3000, "S2")],
            ..Default::default()
        };
        assign_speakers(&mut t, &diar);
        assert_eq!(t.segments[0].speaker_id.as_deref(), Some("S1"));
        assert_eq!(t.segments[1].speaker_id.as_deref(), Some("S2"));
    }

    fn said(start_ms: u64, end_ms: u64, text: &str) -> Transcript {
        let mut line = seg(start_ms, end_ms);
        line.text = text.into();
        Transcript {
            language: None,
            segments: vec![line],
        }
    }

    fn lines(t: &Transcript) -> Vec<(u64, u64, &str, Option<&str>)> {
        t.segments
            .iter()
            .map(|s| {
                (
                    s.start_ms,
                    s.end_ms,
                    s.text.as_str(),
                    s.speaker_id.as_deref(),
                )
            })
            .collect()
    }

    #[test]
    fn a_question_and_its_answer_on_one_line_become_two() {
        let diar = DiarizationResult {
            turns: vec![turn(0, 4100, "S1"), turn(4200, 6000, "S2")],
            ..Default::default()
        };
        let mut t = said(0, 6000, "これを送ってくれますか？はい、送ります。");
        assign_speakers(&mut t, &diar);
        assert_eq!(
            lines(&t),
            [
                (0, 3817, "これを送ってくれますか？", Some("S1")),
                (4200, 6000, "はい、送ります。", Some("S2")),
            ]
        );
        let mut t = said(0, 6000, "Can you send version 2.5 today? Yes, I can.");
        assign_speakers(&mut t, &diar);
        let texts: Vec<_> = lines(&t).into_iter().map(|l| (l.2, l.3)).collect();
        assert_eq!(
            texts,
            [
                ("Can you send version 2.5 today?", Some("S1")),
                ("Yes, I can.", Some("S2"))
            ]
        );
    }

    #[test]
    fn a_line_is_not_cut_inside_a_sentence() {
        for text in [
            "Did you ask Dr. Smith about it",
            "Let us meet at 3 p.m. on Monday",
            "It is in the U.S. Senate now",
            "Is it No. 3 or not",
            "\"Can you come?\" she asked me then",
            "「行けますか？」と聞かれました",
            "行けますか？って聞かれました",
            "\"行けますか？\"と聞かれました",
            "「そうですか。じゃあ行きます。」と言いました",
            "担当はDr. Smithです",
            "Well... I think so",
            "行けますか？とか聞かれました",
            "行けますか？と確認しました",
            "間に合いますか？ということを確認したいです",
            "来週でもいいですか？ということですので、確認します",
            "来週でもいいですか？ということでいいですか",
            "来週でもいいですか？ということではないです",
            "来週でもいいですか？ということであれば、確認します",
            "来週でもいいですか？というわけです",
            "行けますか？といってもらえますか",
            "行けますか？といってもいいですか",
            "Yahoo!ニュースで見ました",
            "We ship on Jan. 5 or so",
            "\"Can you come?\" I asked him",
        ] {
            assert_eq!(
                sentences(&said(0, 3000, text).segments[0], &[]).len(),
                1,
                "{text}"
            );
        }
        for text in [
            "I like it. Me too.",
            "Is it here? No.",
            "そうです。とりあえず行こう。",
            "どうでしたか？とても良かったです。",
            "どうでしたか？とてもすごかったです。",
            "明日は休みですか？ということはすぐ帰れますね。",
            "「行けますか？」「はい、行けます。」",
            "Are you done? No.",
            "これでOK?はい、OKです。",
            "ご迷惑でしたか？とんでもないです。",
            "明日は休みですか？ってことは今日までですね。",
            "以上で終わりですか？ということで、次に行きます。",
            "誰も来ないんですか？というわけで、中止です。",
            "明日は休みですか？といっても午前だけです。",
            "So do I. Me too.",
        ] {
            assert_eq!(
                sentences(&said(0, 3000, text).segments[0], &[]).len(),
                2,
                "{text}"
            );
        }
    }

    #[test]
    fn a_line_stays_whole_without_a_clear_change() {
        // Both speak in the second sentence, and nobody in the first.
        let diar = DiarizationResult {
            turns: vec![
                turn(3000, 6000, "S1"),
                turn(3500, 6000, "S2"),
                turn(9000, 9500, "S3"),
            ],
            ..Default::default()
        };
        let mut t = said(0, 6000, " 今日は寒いです。そうですね。 ");
        assign_speakers(&mut t, &diar);
        assert_eq!(
            lines(&t),
            [(0, 6000, " 今日は寒いです。そうですね。 ", Some("S1"))]
        );
        // No words at all.
        let mut t = said(3000, 4000, "...?!");
        assign_speakers(&mut t, &diar);
        assert_eq!(lines(&t), [(3000, 4000, "...?!", Some("S1"))]);
    }

    #[test]
    fn a_pause_between_a_question_and_its_answer_does_not_hide_the_answer() {
        let diar = DiarizationResult {
            turns: vec![turn(0, 2000, "S1"), turn(10_000, 12_000, "S2")],
            ..Default::default()
        };
        let mut t = said(0, 12_000, "いいですか？いいですよ。");
        assign_speakers(&mut t, &diar);
        assert_eq!(
            lines(&t),
            [
                (0, 2000, "いいですか？", Some("S1")),
                (10_000, 12_000, "いいですよ。", Some("S2"))
            ]
        );
        // The line lasts until the next one begins.
        let mut t = said(0, 12_000, "いいですか？いいですよ。");
        let diar = DiarizationResult {
            turns: vec![turn(0, 2000, "S1"), turn(2200, 4000, "S2")],
            ..Default::default()
        };
        assign_speakers(&mut t, &diar);
        assert_eq!(t.segments.len(), 2);
    }

    #[test]
    fn an_answer_begins_with_the_turn_of_its_speaker() {
        let diar = DiarizationResult {
            turns: vec![turn(0, 2000, "S1"), turn(10_000, 12_000, "S2")],
            ..Default::default()
        };
        let mut t = said(0, 12_000, "いいですか？はい、いいですよ。");
        assign_speakers(&mut t, &diar);
        let times: Vec<_> = lines(&t).into_iter().map(|l| (l.0, l.1)).collect();
        assert_eq!(times, [(0, 1666), (10_000, 12_000)]);
    }

    #[test]
    fn a_short_answer_gets_its_speaker() {
        let diar = DiarizationResult {
            turns: vec![turn(0, 1800, "S1"), turn(1900, 2300, "S2")],
            ..Default::default()
        };
        let mut t = said(0, 2300, "明日の会議には参加できますか？はい。");
        assign_speakers(&mut t, &diar);
        let ids: Vec<_> = lines(&t).into_iter().map(|l| l.3).collect();
        assert_eq!(ids, [Some("S1"), Some("S2")]);
    }

    #[test]
    fn a_turn_that_only_touches_the_line_does_not_get_it() {
        let diar = DiarizationResult {
            turns: vec![turn(0, 1450, "S1"), turn(1500, 1900, "S2")],
            ..Default::default()
        };
        let mut t = said(1000, 2000, "はい。");
        assign_speakers(&mut t, &diar);
        assert_eq!(lines(&t), [(1000, 2000, "はい。", Some("S2"))]);
        // Finding the speakers again gives the same.
        let mut t = said(1000, 2000, "はい。");
        reassign_speakers(&mut t, &diar);
        assert_eq!(lines(&t), [(1000, 2000, "はい。", Some("S2"))]);
        // A nod after the end of the sentence does not take it from who said it.
        let turns = vec![turn(0, 1440, "S1"), turn(1450, 1700, "S2")];
        let diar = DiarizationResult {
            turns,
            ..Default::default()
        };
        let mut t = said(1000, 1900, "と思います。");
        assign_speakers(&mut t, &diar);
        assert_eq!(lines(&t), [(1000, 1900, "と思います。", Some("S1"))]);
        // Two edges of the same person together are more than a touch.
        let turns = vec![
            turn(0, 1450, "S1"),
            turn(1500, 1800, "S2"),
            turn(1850, 6000, "S1"),
        ];
        let mut t = said(1000, 2300, "はい。");
        reassign_speakers(
            &mut t,
            &DiarizationResult {
                turns,
                ..Default::default()
            },
        );
        assert_eq!(lines(&t), [(1000, 2300, "はい。", Some("S1"))]);
        // Nobody else speaks in it.
        let mut t = said(1000, 1500, "はい。");
        assign_speakers(&mut t, &diar);
        assert_eq!(lines(&t), [(1000, 1500, "はい。", Some("S1"))]);
        // Somebody else says a short word in it.
        let turns = vec![turn(0, 1490, "S1"), turn(1600, 1700, "S2")];
        let mut t = said(1000, 2500, "はい。");
        reassign_speakers(
            &mut t,
            &DiarizationResult {
                turns,
                ..Default::default()
            },
        );
        assert_eq!(lines(&t), [(1000, 2500, "はい。", Some("S1"))]);
        // A line shorter than the edge of a turn.
        let diar = DiarizationResult {
            turns: vec![turn(0, 10_000, "S1"), turn(1250, 1450, "S2")],
            ..Default::default()
        };
        let mut t = said(1000, 1400, "はい。");
        assign_speakers(&mut t, &diar);
        assert_eq!(lines(&t), [(1000, 1400, "はい。", Some("S1"))]);
    }

    #[test]
    fn a_sentence_goes_to_nobody_who_is_silent_in_it() {
        let diar = DiarizationResult {
            turns: vec![
                turn(0, 4000, "S1"),
                turn(4000, 6450, "S2"),
                turn(6450, 8000, "S3"),
            ],
            ..Default::default()
        };
        let text = "あいうえおかきくけこさしすせそたちつてと。なにぬねのはひふへほ。まみむめも。やゆよらり。";
        let mut t = said(0, 8000, text);
        assign_speakers(&mut t, &diar);
        let ids: Vec<_> = lines(&t).into_iter().map(|l| l.3).collect();
        assert_eq!(ids, [Some("S1"), Some("S2"), Some("S3")]);
        // The first turn reaches 10 ms into the second sentence, where nobody leads.
        let diar = DiarizationResult {
            turns: vec![
                turn(0, 4010, "S1"),
                turn(4010, 5200, "S2"),
                turn(5200, 6000, "S3"),
            ],
            ..Default::default()
        };
        let text = "あいうえおかきくけこさしすせそたちつてと。なにぬねのはひふへほ。";
        let mut t = said(0, 6000, text);
        assign_speakers(&mut t, &diar);
        let ids: Vec<_> = lines(&t).into_iter().map(|l| l.3).collect();
        assert_eq!(ids, [Some("S1"), Some("S2")]);
    }

    #[test]
    fn the_start_of_the_next_turn_takes_no_short_word() {
        let diar = DiarizationResult {
            turns: vec![turn(0, 2700, "S1"), turn(5600, 9000, "S2")],
            ..Default::default()
        };
        let mut t = said(0, 6000, "来週の月曜日に資料を送ります。はい。");
        assign_speakers(&mut t, &diar);
        assert_eq!(t.segments.len(), 1);
    }

    #[test]
    fn the_end_of_the_turn_before_takes_no_short_word() {
        let diar = DiarizationResult {
            turns: vec![turn(0, 1400, "S2"), turn(1450, 6000, "S1")],
            ..Default::default()
        };
        let mut t = said(1000, 6000, "はい。来週の月曜日までに資料を送ります。");
        assign_speakers(&mut t, &diar);
        assert_eq!(t.segments.len(), 1);
        assert_eq!(t.segments[0].speaker_id.as_deref(), Some("S1"));
    }

    #[test]
    fn a_moment_of_the_next_speaker_takes_no_sentence() {
        let diar = DiarizationResult {
            turns: vec![turn(0, 2700, "S1"), turn(5950, 9000, "S2")],
            ..Default::default()
        };
        let mut t = said(0, 6000, "はい、そうです。じゃあ行きます。");
        assign_speakers(&mut t, &diar);
        assert_eq!(
            lines(&t),
            [(0, 6000, "はい、そうです。じゃあ行きます。", Some("S1"))]
        );
    }

    #[test]
    fn several_short_turns_count_together() {
        let diar = DiarizationResult {
            turns: vec![
                turn(0, 1000, "S1"),
                turn(1000, 2400, "S2"),
                turn(2400, 3400, "S1"),
            ],
            ..Default::default()
        };
        let mut t = said(0, 3400, "一つの文");
        assign_speakers(&mut t, &diar);
        assert_eq!(t.segments[0].speaker_id.as_deref(), Some("S1"));
    }

    #[test]
    fn picks_max_overlap_when_segment_straddles_boundary() {
        // Compare overlaps for the segment from 800 to 1400 ms.
        let mut t = Transcript {
            language: None,
            segments: vec![seg(800, 1400)],
        };
        let diar = DiarizationResult {
            speakers: vec![],
            turns: vec![turn(0, 1000, "S1"), turn(1050, 2000, "S2")],
            ..Default::default()
        };
        assign_speakers(&mut t, &diar);
        assert_eq!(t.segments[0].speaker_id.as_deref(), Some("S2"));
    }

    fn speaker(id: &str, label: &str, name: Option<&str>) -> Speaker {
        Speaker {
            id: id.into(),
            label: label.into(),
            display_name: name.map(str::to_string),
        }
    }

    /// Re-diarizing a meeting touches remote segments only, drops stale remote labels,
    /// keeps the renamed self speaker, and applies the saved system-track shift.
    #[test]
    fn meeting_rediarization_reassigns_remote_segments_only() {
        let mut mic = seg(0, 1000);
        mic.speaker_id = Some(SELF_SPEAKER_ID.into());
        let mut old_fragment = seg(2000, 2500);
        old_fragment.speaker_id = Some("S7".into());
        let mut remote = seg(3000, 4000);
        remote.speaker_id = Some("S1".into());
        let mut t = Transcript {
            language: None,
            segments: vec![mic, old_fragment, remote, seg(9000, 9500)],
        };
        // System-track times; the meeting shifted the system track by 500 ms.
        let diar = DiarizationResult {
            speakers: vec![speaker("S1", "話者1", None)],
            turns: vec![turn(0, 1000, "S1"), turn(1500, 3500, "S1")],
            ..Default::default()
        };
        let me = [speaker(SELF_SPEAKER_ID, "あなた", Some("Daichi"))];
        let speakers =
            reassign_meeting_speakers(&mut t, &diar, &Default::default(), -500, &me, Lang::Ja);

        let ids: Vec<_> = t.segments.iter().map(|s| s.speaker_id.as_deref()).collect();
        // The mic segment overlaps S1 in time but stays self.
        assert_eq!(
            ids,
            vec![Some(SELF_SPEAKER_ID), Some("S1"), Some("S1"), None]
        );
        assert_eq!(speakers.len(), 2);
        assert_eq!(speakers[0].display_name.as_deref(), Some("Daichi"));
        assert_eq!(speakers[1].id, "S1");
        assert_eq!(speakers[1].label, "相手1");
    }

    /// A re-run must not leave labels from the previous diarization on segments that the
    /// new turns do not cover (they would point at a speaker that no longer exists).
    #[test]
    fn rediarization_clears_labels_the_new_turns_do_not_cover() {
        let mut covered = seg(0, 1000);
        covered.speaker_id = Some("S2".into());
        let mut stale = seg(5000, 6000);
        stale.speaker_id = Some("S7".into());
        let mut t = Transcript {
            language: None,
            segments: vec![covered, stale],
        };
        let diar = DiarizationResult {
            speakers: vec![speaker("S1", "話者1", None)],
            turns: vec![turn(0, 1000, "S1")],
            ..Default::default()
        };
        reassign_speakers(&mut t, &diar);
        assert_eq!(t.segments[0].speaker_id.as_deref(), Some("S1"));
        assert_eq!(t.segments[1].speaker_id, None);
    }

    #[test]
    fn meeting_rediarization_applies_the_saved_system_shift() {
        let mut t = Transcript {
            language: None,
            segments: vec![seg(3600, 3900)],
        };
        let diar = DiarizationResult {
            speakers: vec![speaker("S1", "話者1", None)],
            turns: vec![turn(3000, 3500, "S1")],
            ..Default::default()
        };
        let speakers =
            reassign_meeting_speakers(&mut t, &diar, &Default::default(), -500, &[], Lang::Ja);
        assert_eq!(t.segments[0].speaker_id.as_deref(), Some("S1"));
        // No mic segment: no self speaker is invented.
        assert_eq!(speakers.len(), 1);
    }

    #[test]
    fn leaves_none_when_no_overlap() {
        let mut t = Transcript {
            language: None,
            segments: vec![seg(5000, 6000)],
        };
        let diar = DiarizationResult {
            speakers: vec![],
            turns: vec![turn(0, 1000, "S1")],
            ..Default::default()
        };
        assign_speakers(&mut t, &diar);
        assert_eq!(t.segments[0].speaker_id, None);
    }

    #[test]
    fn empty_diarization_is_noop() {
        let mut t = Transcript {
            language: None,
            segments: vec![seg(0, 1000)],
        };
        assign_speakers(&mut t, &DiarizationResult::default());
        assert_eq!(t.segments[0].speaker_id, None);
    }

    fn seg_t(start_ms: u64, end_ms: u64, text: &str) -> Segment {
        Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: text.into(),
            speaker_id: None,
        }
    }
    fn spk(id: &str) -> Speaker {
        Speaker {
            id: id.into(),
            label: id.into(),
            display_name: None,
        }
    }

    #[test]
    fn merge_tracks_interleaves_by_time_and_labels_self() {
        let mic = Transcript {
            language: Some("ja".into()),
            segments: vec![seg_t(500, 1000, "mic-a"), seg_t(2500, 3000, "mic-b")],
        };
        let system = Transcript {
            language: Some("ja".into()),
            segments: vec![seg_t(0, 400, "sys-a"), seg_t(1500, 2000, "sys-b")],
        };
        let (merged, speakers) = merge_tracks(mic, system, vec![spk("S1")], Lang::Ja, 0);
        // Order by time.
        let texts: Vec<&str> = merged.segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["sys-a", "mic-a", "sys-b", "mic-b"]);
        // Mic segments use self.
        assert_eq!(
            merged.segments[1].speaker_id.as_deref(),
            Some(SELF_SPEAKER_ID)
        ); // mic-a
        assert_eq!(
            merged.segments[3].speaker_id.as_deref(),
            Some(SELF_SPEAKER_ID)
        ); // mic-b
           // List self first, then remote speakers with unchanged IDs.
        assert_eq!(speakers.len(), 2);
        assert_eq!(speakers[0].id, SELF_SPEAKER_ID);
        assert_eq!(speakers[0].label, "あなた");
        assert_eq!(speakers[1].id, "S1");
        assert_eq!(speakers[1].label, "相手1");
    }

    #[test]
    fn merge_tracks_no_self_speaker_when_mic_empty() {
        let system = Transcript {
            language: Some("ja".into()),
            segments: vec![seg_t(0, 500, "sys")],
        };
        let (merged, speakers) =
            merge_tracks(Transcript::default(), system, vec![spk("S1")], Lang::Ja, 0);
        assert_eq!(merged.segments.len(), 1);
        // Omit self when the mic captured no speech.
        assert_eq!(speakers.len(), 1);
        assert_eq!(speakers[0].id, "S1");
        assert_eq!(speakers[0].label, "相手1");
    }

    /// English labels use You and Guest N.
    #[test]
    fn merge_tracks_english_labels() {
        let mic = Transcript {
            language: Some("en".into()),
            segments: vec![seg_t(0, 500, "mic")],
        };
        let system = Transcript {
            language: Some("en".into()),
            segments: vec![seg_t(600, 900, "sys")],
        };
        let (_, speakers) = merge_tracks(mic, system, vec![spk("S1"), spk("S2")], Lang::En, 0);
        assert_eq!(speakers[0].label, "You");
        assert_eq!(speakers[1].label, "Guest 1");
        assert_eq!(speakers[2].label, "Guest 2");
    }

    #[test]
    fn merge_tracks_stable_order_same_start() {
        // Keep mic before system audio for identical start times.
        let mic = Transcript {
            language: None,
            segments: vec![seg_t(1000, 1200, "mic")],
        };
        let system = Transcript {
            language: None,
            segments: vec![seg_t(1000, 1500, "sys")],
        };
        let (merged, _) = merge_tracks(mic, system, vec![], Lang::Ja, 0);
        assert_eq!(merged.segments[0].text, "mic");
        assert_eq!(merged.segments[1].text, "sys");
    }

    /// The mic starts δ after the system track, so a reply at mic-time 200 ms was really
    /// spoken at 800 ms. Without the correction it sorts before the question it answers
    /// (Issue #65). Mutation check: removing the shift makes this fail.
    #[test]
    fn merge_tracks_corrects_the_mic_start_offset() {
        let system = Transcript {
            language: None,
            segments: vec![seg_t(0, 1000, "question"), seg_t(1500, 2000, "follow-up")],
        };
        let mic = Transcript {
            language: None,
            segments: vec![seg_t(200, 800, "reply")],
        };
        let (merged, _) = merge_tracks(mic.clone(), system.clone(), vec![], Lang::Ja, 600);
        let texts: Vec<&str> = merged.segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["question", "reply", "follow-up"]);
        assert_eq!(
            (merged.segments[1].start_ms, merged.segments[1].end_ms),
            (800, 1400)
        );

        // A negative offset (mic started first) shifts the system track instead.
        let (merged, _) = merge_tracks(mic, system, vec![], Lang::Ja, -300);
        assert_eq!(merged.segments[0].text, "reply");
        assert_eq!(merged.segments[1].text, "question");
        assert_eq!(merged.segments[1].start_ms, 300);
    }
}
