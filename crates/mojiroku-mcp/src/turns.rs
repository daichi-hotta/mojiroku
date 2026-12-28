//! Join the short saved lines of a transcript into turns, so the speaker's name is not repeated in
//! front of every sentence and a long meeting costs a client less of its context (Issue #593).

use mojiroku_core::{Segment, Transcript};

/// A turn this long ends at the next line, so a monologue does not become one huge line.
const MAX_TURN_CHARS: usize = 1_000;

/// Join neighbouring lines of the same speaker id with one space, in Japanese too. Lines without a
/// speaker stay as they are: nobody knows whether one person said them.
pub fn join_turns(transcript: Transcript) -> Transcript {
    let mut turns: Vec<Segment> = Vec::new();
    for line in transcript.segments {
        match turns.last_mut() {
            Some(turn)
                if line.speaker_id.is_some()
                    && turn.speaker_id == line.speaker_id
                    && turn.text.chars().count() < MAX_TURN_CHARS =>
            {
                let joined = format!("{} {}", turn.text.trim_end(), line.text.trim_start());
                turn.text = joined.trim().to_string();
                turn.end_ms = line.end_ms;
            }
            _ => turns.push(line),
        }
    }
    Transcript {
        segments: turns,
        ..transcript
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mojiroku_core::{lang::Lang, summarize::transcript_with_speaker_names, Speaker};

    /// The answer for these lines. S1 and S3 are two people called Tanaka.
    fn answer(lines: &[(Option<&str>, &str)]) -> String {
        let segments = (0u32..)
            .zip(lines)
            .map(|(idx, (speaker, text))| Segment {
                idx,
                start_ms: u64::from(idx) * 1_000,
                end_ms: u64::from(idx + 1) * 1_000,
                text: text.to_string(),
                speaker_id: speaker.map(str::to_string),
            })
            .collect();
        let speakers =
            [("S1", "Tanaka"), ("S2", "Suzuki"), ("S3", "Tanaka")].map(|(id, name)| Speaker {
                id: id.into(),
                label: id.into(),
                display_name: Some(name.into()),
            });
        let transcript = Transcript {
            language: None,
            segments,
        };
        transcript_with_speaker_names(&join_turns(transcript), Lang::En, &speakers)
    }

    #[test]
    fn neighbouring_lines_of_a_speaker_become_one_line() {
        assert_eq!(
            answer(&[
                (Some("S1"), "The release is"),
                (Some("S1"), "on Friday."),
                (Some("S2"), "Good."),
                (Some("S1"), "来週です。"),
                (Some("S1"), " 確認します。"),
            ]),
            "Tanaka: The release is on Friday.\nSuzuki: Good.\nTanaka: 来週です。 確認します。\n"
        );
    }

    #[test]
    fn lines_without_a_speaker_are_never_joined() {
        assert_eq!(
            answer(&[
                (None, "One."),
                (None, "Two."),
                (Some("S1"), "Three."),
                (None, "Four."),
                (Some("S1"), "Five."),
            ]),
            "One.\nTwo.\nTanaka: Three.\nFour.\nTanaka: Five.\n"
        );
    }

    #[test]
    fn two_speakers_with_the_same_name_stay_two_turns() {
        assert_eq!(
            answer(&[(Some("S1"), "Hello."), (Some("S3"), "Hi.")]),
            "Tanaka: Hello.\nTanaka: Hi.\n"
        );
    }

    #[test]
    fn a_long_turn_ends_at_the_next_line() {
        // Characters count, not bytes: 999 Japanese characters still take one more line.
        let almost = "あ".repeat(MAX_TURN_CHARS - 1);
        assert_eq!(
            answer(&[
                (Some("S1"), &almost),
                (Some("S1"), "い"),
                (Some("S1"), "う"),
                (Some("S1"), "え"),
            ]),
            format!("Tanaka: {almost} い\nTanaka: う え\n")
        );
        let full = "あ".repeat(MAX_TURN_CHARS);
        assert_eq!(
            answer(&[(Some("S1"), &full), (Some("S1"), "い")]),
            format!("Tanaka: {full}\nTanaka: い\n")
        );
    }
}
