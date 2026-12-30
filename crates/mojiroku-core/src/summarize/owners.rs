//! Whom the owner of a to-do means. Minutes write it as free text: 「田中部長とさとう」, "Kim and/or the R&D
//! team". No rule can part that into people, so nothing is parted: the user and everybody whom the user gave
//! a name are looked for in it. Text that can mean two of them is found for both, because a to-do too many
//! can be seen in the list, and a missing one cannot.
use crate::merge::SELF_SPEAKER_ID;
use crate::store::participant::{name_key, person_key};
use std::collections::HashSet;

/// What the minutes call the user, and what [`Owners::people`] does.
const SELF_WORDS: [&str; 3] = ["自分", "Me", SELF];
const SELF: &str = "self";

/// What the minutes call all of them, and what [`Owners::people`] does.
const EVERYONE_WORDS: [&str; 14] = [
    "全員",
    "全メンバー",
    "皆",
    "みんな",
    "みな",
    "各自",
    "参加者",
    "メンバー",
    "チーム",
    "Everyone",
    "Everybody",
    "All",
    "Team",
    "Members",
];
const EVERYONE: &str = "everyone";

/// The people who can own a to-do.
pub(crate) struct Owners(Vec<Person>);

struct Person {
    /// `self`, `everyone` or the name.
    shown: String,
    key: String,
    /// The name without spaces, when it has Japanese characters, and its parts with such characters.
    whole: Vec<char>,
    parts: Vec<Vec<char>>,
    /// Its words in Latin letters.
    words: Vec<String>,
    /// Where a speaker has the name.
    recordings: HashSet<String>,
}

impl Owners {
    /// `named` has the recording, the id and the name of every speaker with a name.
    pub(crate) fn new(named: &[(String, String, String)]) -> Self {
        let words = |words: &[&str], shown: &str| -> Vec<Person> {
            let person = |word: &&str| Person::new(word, shown);
            words.iter().map(person).collect()
        };
        let mut people = words(&SELF_WORDS, SELF);
        people.extend(words(&EVERYONE_WORDS, EVERYONE));
        // The user has the same name in a recording where they are no speaker of their own.
        let of_user = named.iter().filter(|(_, id, _)| id == SELF_SPEAKER_ID);
        let of_user: HashSet<String> = of_user.map(|(_, _, name)| person_key(name)).collect();
        for (recording, _, name) in named {
            let key = person_key(name);
            if key.is_empty() {
                continue;
            }
            let shown = if of_user.contains(&key) { SELF } else { name };
            let person = Person::new(name, shown.trim());
            let at = people.iter().position(|p| p.key == key);
            let at = at.unwrap_or_else(|| {
                people.push(Person::new(name, shown.trim()));
                people.len() - 1
            });
            // 「佐藤 花子」 tells more than 「佐藤花子」.
            if person.parts.len() + person.words.len()
                > people[at].parts.len() + people[at].words.len()
            {
                (people[at].parts, people[at].words) = (person.parts, person.words);
            }
            people[at].recordings.insert(recording.clone());
        }
        Self(people)
    }

    /// Everybody whom `owner` can mean in the minutes of `recording`, each once: the user as `self`, a team as
    /// `everyone`, others by name.
    pub(crate) fn people(&self, owner: &str, recording: &str) -> Vec<String> {
        let text = name_key(owner);
        let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        let words = latin_words(&text);
        let mut found = self.find(chars.len(), recording, |p, at| p.in_chars(&chars, at));
        found.extend(self.find(words.len(), recording, |p, at| p.in_words(&words, at)));
        let mut seen = HashSet::new();
        found.retain(|name| seen.insert(name.clone()));
        found
    }

    /// The longest name at each place, and of names as long as each other those of the same recording.
    /// `matched` gives the length of the name at a place, and whether it is all of it.
    fn find(
        &self,
        end: usize,
        recording: &str,
        matched: impl Fn(&Person, usize) -> Option<(usize, bool)>,
    ) -> Vec<String> {
        let mut found = Vec::new();
        let mut at = 0;
        while at < end {
            let ranked: Vec<_> = self
                .0
                .iter()
                .filter_map(|p| {
                    let (length, is_all) = matched(p, at)?;
                    let is_here = p.recordings.contains(recording);
                    Some(((length, is_here, is_here && is_all), &p.shown))
                })
                .collect();
            let best = ranked.iter().map(|(rank, _)| *rank).max();
            let names = ranked.iter().filter(|(rank, _)| Some(*rank) == best);
            found.extend(names.map(|(_, name)| (*name).clone()));
            at += best.map_or(1, |(length, ..)| length);
        }
        found
    }
}

impl Person {
    fn new(name: &str, shown: &str) -> Self {
        let text = name_key(name);
        let is_japanese = |part: &Vec<char>| part.iter().any(|c| is_japanese(*c));
        let chars = |part: &str| part.chars().collect::<Vec<char>>();
        let parts = text.split(|c: char| c.is_whitespace() || c == '・');
        Self {
            shown: shown.into(),
            key: person_key(name),
            whole: Some(text.chars().filter(|c| !c.is_whitespace()).collect())
                .filter(is_japanese)
                .unwrap_or_default(),
            parts: parts.map(chars).filter(is_japanese).collect(),
            words: latin_words(&text),
            recordings: HashSet::new(),
        }
    }

    /// The name, a part of it, or the family name of 「佐藤花子」. Where that ends is not known, so it is what
    /// the text has in common with the beginning of the name.
    fn in_chars(&self, text: &[char], at: usize) -> Option<(usize, bool)> {
        if self.whole.is_empty() {
            return None;
        }
        let has =
            |name: &[char]| text[at..].starts_with(name) && stands_alone(text, at, name.len());
        if has(&self.whole) {
            return Some((self.whole.len(), true));
        }
        if let Some(part) = self.parts.iter().filter(|p| has(p)).max_by_key(|p| p.len()) {
            return Some((part.len(), false));
        }
        let both = self.whole.iter().zip(&text[at..]);
        let common = both.take_while(|(a, b)| a == b && is_kanji(**a)).count();
        let is_family_name = self.parts.len() == 1 && common > 0 && stands_alone(text, at, common);
        is_family_name.then_some((common, false))
    }

    /// The name or a word of it.
    fn in_words(&self, text: &[String], at: usize) -> Option<(usize, bool)> {
        if !self.words.is_empty() && text[at..].starts_with(&self.words) {
            return Some((self.words.len(), self.whole.is_empty()));
        }
        // Not the "J" of "J. Smith".
        let is_word = self.words.contains(&text[at]) && text[at].chars().count() > 1;
        is_word.then_some((1, false))
    }
}

/// Whether the name at `at` is not a piece of another one: 「林」 in 「小林」 or 「林田」, 「キム」 in 「キムラ」. A
/// longer name in kanji can have a title beside it: 「佐藤部長」.
fn stands_alone(text: &[char], at: usize, length: usize) -> bool {
    let before = at.checked_sub(1).map(|i| text[i]);
    let after = text.get(at + length).copied();
    let goes_on = |c: char, beside: Option<char>| {
        beside.is_some_and(|b| is_katakana(c) && is_katakana(b) || length == 1 && is_kanji(b))
    };
    !goes_on(text[at], before) && !goes_on(text[at + length - 1], after)
}

fn latin_words(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric() || is_japanese(c));
    words.filter(|w| !w.is_empty()).map(String::from).collect()
}

fn is_japanese(c: char) -> bool {
    is_kanji(c) || is_katakana(c) || ('ぁ'..='ゖ').contains(&c)
}

fn is_kanji(c: char) -> bool {
    matches!(c, '々' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3347F}')
}

fn is_katakana(c: char) -> bool {
    ('ァ'..='ヺ').contains(&c) || c == 'ー'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(speakers: &[(&str, &str, &str)], cases: &[(&str, &[&str])]) {
        let own =
            |(r, id, name): &(&str, &str, &str)| (r.to_string(), id.to_string(), name.to_string());
        let owners = Owners::new(&speakers.iter().map(own).collect::<Vec<_>>());
        for (owner, expected) in cases {
            let mut people = owners.people(owner, "r1");
            people.sort();
            let mut expected = expected.to_vec();
            expected.sort();
            assert_eq!(people, expected, "{owner}");
        }
    }

    #[test]
    fn the_user_and_a_team_are_found_without_any_name() {
        check(
            &[],
            &[
                ("自分", &["self"]),
                ("自分（経理）", &["self"]),
                ("自分とさくら", &["self"]),
                ("Me and Leo", &["self"]),
                ("self", &["self"]),
                ("James", &[]),
                ("全員", &["everyone"]),
                ("参加者全員", &["everyone"]),
                ("皆さん", &["everyone"]),
                ("皆川さん", &[]),
                ("各自", &["everyone"]),
                ("The whole team", &["everyone"]),
                ("Allen", &[]),
                // Somebody else in the next meeting.
                ("話者2", &[]),
                ("Speaker 2 and Guest 1", &[]),
                ("", &[]),
            ],
        );
    }

    #[test]
    fn a_to_do_is_found_for_everybody_its_owner_can_mean() {
        let speakers = [
            ("r1", SELF_SPEAKER_ID, "佐藤 花子"),
            ("r1", "S1", "さとう"),
            ("r1", "S2", "Smith, John"),
            ("r1", "S3", "J・スミス"),
            ("r1", "S4", "Kim"),
            ("r1", "S5", "田中一郎"),
            ("r1", "S6", "林 太郎"),
            ("r1", "S7", "佐々木"),
        ];
        check(
            &speakers,
            &[
                ("佐藤 花子", &["self"]),
                ("佐藤花子", &["self"]),
                ("佐藤　花子、田中", &["self", "田中一郎"]),
                ("佐藤課長", &["self"]),
                ("花子さん", &["self"]),
                ("田中部長とさとう", &["田中一郎", "さとう"]),
                ("さとうと田中", &["さとう", "田中一郎"]),
                ("営業の田中さん（東京）", &["田中一郎"]),
                ("Smith, John and Kim", &["Smith, John", "Kim"]),
                ("Kim and/or John", &["Smith, John", "Kim"]),
                ("KIM; Lee", &["Kim"]),
                ("Kimberly", &[]),
                ("スミス・田中", &["J・スミス", "田中一郎"]),
                ("ゴールドスミス", &[]),
                ("林さん", &["林 太郎"]),
                ("小林", &[]),
                ("林田", &[]),
                ("佐々木", &["佐々木"]),
                ("R&D", &[]),
                ("全員（田中以外）", &["everyone", "田中一郎"]),
            ],
        );
    }

    #[test]
    fn a_name_from_another_recording_counts_after_those_of_this_one() {
        let speakers = [
            ("r2", SELF_SPEAKER_ID, "佐藤 花子"),
            ("r1", "S1", "佐藤花子"),
            ("r1", "S2", "鈴木一郎"),
            ("r2", "S1", "鈴木 次郎"),
            ("r2", "S2", "Leo"),
            ("r1", "S3", "Sam"),
            ("r1", "S4", "Sam Lee"),
            ("r1", "S5", "自分"),
        ];
        check(
            &speakers,
            &[
                // The user, though a speaker like others in this recording.
                ("佐藤", &["self"]),
                ("鈴木", &["鈴木一郎"]),
                ("鈴木次郎", &["鈴木 次郎"]),
                ("Leo", &["Leo"]),
                ("Sam", &["Sam"]),
                ("Sam Lee", &["Sam Lee"]),
                ("自分", &["self"]),
            ],
        );
        // One person in two spellings.
        let speakers = [("r2", "S1", "佐藤花子"), ("r1", "S1", "佐藤 花子")];
        check(
            &speakers,
            &[("花子さん", &["佐藤花子"]), ("佐藤", &["佐藤花子"])],
        );
        // Two of the same family name: it can be either.
        let speakers = [
            ("r1", SELF_SPEAKER_ID, "佐藤 花子"),
            ("r1", "S1", "佐藤一郎"),
        ];
        check(&speakers, &[("佐藤さん", &["self", "佐藤一郎"])]);
    }
}
