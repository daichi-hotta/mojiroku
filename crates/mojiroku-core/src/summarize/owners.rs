//! Whom the owner of a to-do means. Minutes write it as free text: 「田中部長とさとう」, "Kim and/or the R&D
//! team". No rule can part that into people, so nothing is parted: the user and everybody whom the user gave
//! a name are looked for in it. Text that can mean two of them is found for both. When the text says more than
//! was found, [`Owner::is_clear`] is false, and Home offers the to-do below the list of everybody else. So a
//! rule that misses somebody hides nothing, and none here has to be complete.
use crate::merge::SELF_SPEAKER_ID;
use crate::store::participant::{name_key, person_key};
use std::collections::HashSet;
use std::ops::Range;

/// What the minutes call the user, and what [`Owners::people`] does.
const SELF_WORDS: [&str; 3] = ["自分", "Me", SELF];
const SELF: &str = "self";

/// What the minutes call all of them, and what [`Owners::people`] does.
const EVERYONE_WORDS: [&str; 20] = [
    "全員",
    "全メンバー",
    "皆",
    "みんな",
    "みなさん",
    "みなさま",
    "各自",
    "一同",
    "参加者",
    "出席者",
    "全社員",
    "メンバー",
    "チーム",
    "Everyone",
    "Everybody",
    "All",
    "Team",
    "Members",
    "Participants",
    "Attendees",
];
const EVERYONE: &str = "everyone";

/// What can stand after a name without being a part of it. [`HONORIFICS`] can also be saved with the name.
const TITLES: [&str; 17] = [
    "部長",
    "課長",
    "係長",
    "社長",
    "会長",
    "専務",
    "常務",
    "主任",
    "教授",
    "先生",
    "殿",
    "君",
    "マネージャー",
    "マネジャー",
    "リーダー",
    "ディレクター",
    "エンジニア",
];
const HONORIFICS: [&str; 6] = ["さん", "さま", "様", "氏", "くん", "ちゃん"];
/// What can go on in hiragana after a name in hiragana: 「さくらとレオ」, but not 「まりこ」 for 「まり」.
const PARTICLES: [&str; 4] = ["と", "や", "が", "は"];
/// What can stand between two owners, or beside one, and is nobody.
const JOINS: [&str; 5] = ["and", "or", "both", "及び", "および"];
/// 「全員（田中以外）」 is everybody but the one with the name.
const EXCEPT: [&str; 6] = ["以外", "除", "except", "excluding", "without", "but"];
/// "Team lead" is one person.
const LEADERS: [&str; 3] = ["lead", "leader", "manager"];
/// Words in a name that others have too.
const LATIN_TITLES: [&str; 6] = ["dr", "mr", "mrs", "ms", "prof", "san"];

pub(crate) struct Owner {
    /// Everybody whom it can mean, each once: the user as `self`, others by name. A team is `everyone`, but
    /// not beside somebody, whom it only describes: 「田中（営業チーム）」.
    pub people: Vec<String>,
    /// Whether nobody else can be meant: the text has only names of this recording in it, and none is a guess.
    pub is_clear: bool,
}

/// The text of an owner without its spaces, and before which characters there was one.
struct Text {
    chars: Vec<char>,
    breaks: HashSet<usize>,
}

/// How much of a name the text has.
#[derive(Clone, Copy, PartialEq)]
enum Match {
    /// Perhaps the family name of a name without a space.
    Guess,
    Part,
    All,
}

/// Who was found, which places they take, and whether each is somebody of this recording and no guess.
struct Found {
    names: Vec<String>,
    taken: HashSet<usize>,
    is_sure: bool,
}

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
    /// One of the fixed words for the user and a team, which mean the same in every recording.
    is_word: bool,
}

impl Owners {
    /// `named` has the recording, the id and the name of every speaker with a name.
    pub(crate) fn new(named: &[(String, String, String)]) -> Self {
        let words = |words: &[&str], shown: &str| -> Vec<Person> {
            let person = |word: &&str| Person {
                is_word: true,
                ..Person::new(word, shown)
            };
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

    /// Whom `owner` means in the minutes of `recording`.
    pub(crate) fn find(&self, owner: &str, recording: &str) -> Owner {
        let text = name_key(owner);
        // Not the user: "self-service team".
        let latin = text.replace("self-", "");
        let words = latin_words(&latin);
        let chars = Text::new(&text);
        let is_nobody =
            |word: &String| JOINS.contains(&word.as_str()) || LATIN_TITLES.contains(&word.as_str());
        type Places = HashSet<usize>;
        let says_more = |chars: &Text, words: &[String], in_chars: &Places, in_words: &Places| {
            let mut rest = words.iter().enumerate();
            chars.says_more(in_chars)
                || rest.any(|(at, word)| !in_words.contains(&at) && !is_nobody(word))
        };
        let key = person_key(owner);
        let is_named = |p: &&Person| p.key == key && p.recordings.contains(recording);
        if let Some(person) = self.0.iter().find(is_named) {
            // 「田中」 or 「田中（営業）」 here can be the 「田中さん」 or the 「田中 一郎」 of another recording.
            let bare = around_brackets(&text).map_or(text.clone(), |(outside, _)| outside);
            let (bare_chars, bare_words) = (Text::new(&bare), latin_words(&bare));
            let can_be = |p: &Person| {
                let (in_chars, in_words) = p.places(&bare_chars, &bare_words);
                let is_same = p.whole == person.whole && p.words == person.words;
                let is_found = !in_chars.is_empty() || !in_words.is_empty();
                is_same || is_found && !says_more(&bare_chars, &bare_words, &in_chars, &in_words)
            };
            let mut others = self.0.iter().filter(|p| p.shown != person.shown);
            return Owner {
                people: vec![person.shown.clone()],
                is_clear: !others.any(can_be),
            };
        }
        let excepts = |word: &&str| {
            words.iter().any(|w| w == word) || !word.is_ascii() && text.contains(*word)
        };
        if EXCEPT.iter().any(excepts) {
            return Owner {
                people: Vec::new(),
                is_clear: false,
            };
        }
        // 「営業」 in 「鈴木（営業）」 only describes them, also where somebody is saved as 「田中 営業」. So beside
        // somebody only complete names of this recording count in the brackets.
        if let Some((outside, inside)) = around_brackets(&text) {
            let mut people = self.find(&outside, recording).people;
            if people.iter().any(|name| name != EVERYONE) {
                let (chars, words) = (Text::new(&inside), latin_words(&inside));
                let is_whole =
                    |found: Option<(usize, Match)>| found.is_some_and(|f| f.1 == Match::All);
                let is_inside = |p: &&Person| {
                    (p.shown == SELF && p.is_word || p.recordings.contains(recording))
                        && ((0..chars.chars.len()).any(|at| is_whole(p.in_chars(&chars, at)))
                            || (0..words.len()).any(|at| is_whole(p.in_words(&words, at))))
                };
                for person in self.0.iter().filter(is_inside) {
                    if !people.contains(&person.shown) {
                        people.push(person.shown.clone());
                    }
                }
                return Owner {
                    people,
                    is_clear: false,
                };
            }
        }
        let in_chars = |p: &Person, at| p.in_chars(&chars, at);
        // 「サム・スミス」 can be one name, or two. 「佐藤・田中」 is always two.
        let is_dot = |last: usize, at: usize| {
            let is_name = is_katakana(chars.chars[last - 1]) && is_katakana(chars.chars[at]);
            last == at || is_name && chars.chars[last..at].iter().all(|c| *c == '・')
        };
        let is_longer = |p: &Person, place: Range<usize>| {
            p.whole.len() > place.len() && p.whole.starts_with(&chars.chars[place])
        };
        let in_chars = self.find_in(chars.chars.len(), recording, in_chars, is_longer, is_dot);
        let goes_on = words_that_go_on(&latin);
        let in_words = |p: &Person, at| p.in_words(&words, at);
        let is_longer = |p: &Person, place: Range<usize>| {
            p.words.len() > place.len() && p.words.starts_with(&words[place])
        };
        let in_words = self.find_in(words.len(), recording, in_words, is_longer, |last, at| {
            last == at && goes_on.contains(&at)
        });
        let mut is_clear = in_chars.is_sure
            && in_words.is_sure
            && !says_more(&chars, &words, &in_chars.taken, &in_words.taken);
        let mut people = in_chars.names;
        people.extend(in_words.names);
        let mut seen = HashSet::new();
        people.retain(|name| seen.insert(name.clone()));
        if people.len() > 1 && seen.contains(EVERYONE) {
            people.retain(|name| name != EVERYONE);
            is_clear = false;
        }
        is_clear &= !people.is_empty();
        Owner { people, is_clear }
    }

    /// The longest name at each place, and of names as long as each other those of the same recording. A longer
    /// one from another recording does not hide somebody of this one: with "Sam" and "Lee" here, "Sam, Lee" is
    /// not only the "Sam Lee" of last week.
    /// `matched` gives the length of what the text has of a name at a place, `is_longer` whether a name begins
    /// with what stands there, and `goes_on` whether the end of one and the start of the next can be in one name.
    fn find_in(
        &self,
        end: usize,
        recording: &str,
        matched: impl Fn(&Person, usize) -> Option<(usize, Match)>,
        is_longer: impl Fn(&Person, Range<usize>) -> bool,
        goes_on: impl Fn(usize, usize) -> bool,
    ) -> Found {
        let mut found = Found {
            names: Vec::new(),
            taken: HashSet::new(),
            is_sure: true,
        };
        // Whom the name before means, and where it ends.
        let mut last: (Vec<String>, usize) = (Vec::new(), 0);
        let mut at = 0;
        while at < end {
            let ranked: Vec<_> = self
                .0
                .iter()
                .filter_map(|p| {
                    let (length, kind) = matched(p, at)?;
                    let is_here = p.recordings.contains(recording);
                    let rank = (length, is_here, is_here && kind == Match::All);
                    Some((rank, kind, p))
                })
                .collect();
            let Some(best) = ranked.iter().map(|(rank, ..)| *rank).max() else {
                at += 1;
                continue;
            };
            let ranks = ranked.iter().map(|(rank, ..)| *rank);
            let all_here = ranks.filter(|rank| rank.2).max();
            let is_found = |rank| rank == best || Some(rank) == all_here;
            let found_here = ranked.iter().filter(|(rank, ..)| is_found(*rank));
            let names: Vec<String> = found_here.map(|(.., p)| p.shown.clone()).collect();
            for (rank, kind, p) in &ranked {
                found.is_sure &= if is_found(*rank) {
                    (rank.1 || p.is_word) && *kind != Match::Guess
                } else {
                    // Somebody else whom it can mean: the 「田中 一郎」 of another recording.
                    rank.0 < best.0 && !is_longer(p, at..at + best.0) || names.contains(&p.shown)
                };
            }
            // "Sam Smith" is neither Sam Jones nor Lee Smith.
            let is_one_name = !last.0.is_empty()
                && goes_on(last.1, at)
                && !names.iter().any(|name| last.0.contains(name));
            found.is_sure &= !is_one_name;
            found.names.extend(names.iter().cloned());
            let length = all_here.filter(|_| !best.1).unwrap_or(best).0;
            found.taken.extend(at..at + length);
            at += length;
            last = (names, at);
        }
        found
    }
}

impl Text {
    fn new(text: &str) -> Self {
        let (mut chars, mut breaks) = (Vec::new(), HashSet::new());
        for c in text.chars() {
            if c.is_whitespace() {
                breaks.insert(chars.len());
            } else {
                chars.push(c);
            }
        }
        Self { chars, breaks }
    }

    /// Whether something in Japanese is left beside the names at `taken`, other than their titles and joins. A
    /// title of its own is somebody: 「自分と社長」.
    fn says_more(&self, taken: &HashSet<usize>) -> bool {
        let is_left = |at: &usize| !taken.contains(at) && is_japanese(self.chars[*at]);
        let mut at = 0;
        while at < self.chars.len() {
            let part: String = (at..self.chars.len())
                .take_while(is_left)
                .map(|i| self.chars[i])
                .collect();
            let mut rest = part.as_str();
            if at > 0 && taken.contains(&(at - 1)) {
                let mut titles = TITLES.iter().chain(&HONORIFICS);
                while let Some(after) = titles.find_map(|title| rest.strip_prefix(*title)) {
                    rest = after;
                    titles = TITLES.iter().chain(&HONORIFICS);
                }
            }
            let (start, end) = (at, at + part.chars().count());
            // 「と」 joins nobody at an end or before a space only: 「はると」 is not 「はる」.
            let next = self.chars.get(end).filter(|c| c.is_alphanumeric());
            let is_between = start > 0 && next.is_some();
            let is_apart = !self.breaks.contains(&end) || self.breaks.contains(&start);
            let mut joins = PARTICLES.iter().chain(&JOINS);
            let is_join = joins.any(|join| rest == *join) && is_between && is_apart;
            if !rest.is_empty() && !is_join {
                return true;
            }
            at = end + 1;
        }
        false
    }
}

impl Person {
    fn new(name: &str, shown: &str) -> Self {
        // 「さくら（営業）」 and 「さとうさん」 are in the minutes without the addition too.
        let text = name_key(name);
        let bare = text
            .split(['(', '[', '【'])
            .next()
            .unwrap_or_default()
            .trim();
        let bare = HONORIFICS.iter().fold(bare, |n, h| {
            n.strip_suffix(h).filter(|n| !n.is_empty()).unwrap_or(n)
        });
        let text = if bare.is_empty() || shown == EVERYONE {
            &text
        } else {
            bare
        };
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
            words: latin_words(text),
            recordings: HashSet::new(),
            is_word: false,
        }
    }

    /// Where the text has anything of the name: in its characters, and in its words.
    fn places(&self, chars: &Text, words: &[String]) -> (HashSet<usize>, HashSet<usize>) {
        let all = |end: usize, matched: &dyn Fn(usize) -> Option<(usize, Match)>| {
            let places = (0..end).filter_map(|at| Some(at..at + matched(at)?.0));
            places.flatten().collect()
        };
        (
            all(chars.chars.len(), &|at| self.in_chars(chars, at)),
            all(words.len(), &|at| self.in_words(words, at)),
        )
    }

    /// The name, a part of it, or the family name of 「佐藤花子」. Where that ends is not known, so it is what
    /// the text has in common with the beginning of the name.
    fn in_chars(&self, text: &Text, at: usize) -> Option<(usize, Match)> {
        if self.whole.is_empty() {
            return None;
        }
        let has = |name: &[char]| {
            text.chars[at..].starts_with(name) && self.stands_alone(text, at, name.len())
        };
        if has(&self.whole) {
            return Some((self.whole.len(), Match::All));
        }
        if let Some(part) = self.parts.iter().filter(|p| has(p)).max_by_key(|p| p.len()) {
            return Some((part.len(), Match::Part));
        }
        let both = self.whole.iter().zip(&text.chars[at..]);
        let common = both.take_while(|(a, b)| a == b && is_kanji(**a)).count();
        // Not of the words for the user and a team, which are in no recording.
        let has_family_name = self.parts.len() == 1 && !self.recordings.is_empty();
        let is_family_name = has_family_name && common > 0 && self.stands_alone(text, at, common);
        is_family_name.then_some((common, Match::Guess))
    }

    /// The name or a word of it, but not when it only says whose: "Sam's manager".
    fn in_words(&self, text: &[String], at: usize) -> Option<(usize, Match)> {
        let mut after = text[at..].iter().skip_while(|w| self.words.contains(w));
        if after.next().is_some_and(|word| word == "s") {
            return None;
        }
        self.words_at(text, at)
    }

    fn words_at(&self, text: &[String], at: usize) -> Option<(usize, Match)> {
        let next = text.get(at + 1).map_or("", |word| word);
        if self.shown == EVERYONE && LEADERS.contains(&next) {
            return None;
        }
        // Of 「J・スミス」 the "J" alone says nothing, and of "J. Smith" neither.
        let is_initial = matches!(&self.words[..], [word] if word.chars().count() == 1);
        let can_be_all = self.whole.is_empty() || !is_initial;
        if !self.words.is_empty() && can_be_all && text[at..].starts_with(&self.words) {
            let is_all = self.whole.is_empty();
            let kind = if is_all { Match::All } else { Match::Part };
            return Some((self.words.len(), kind));
        }
        let word = &text[at];
        let is_word = self.words.contains(word)
            && word.chars().count() > 1
            && !LATIN_TITLES.contains(&word.as_str());
        is_word.then_some((1, Match::Part))
    }

    /// Whether the name at `at` is not a piece of another one: 「林」 in 「小林」, 「久保」 in 「久保田」, 「キム」 in
    /// 「キムラ」, 「りこ」 in 「まりこ」. A team can have any word before it: 「デザインチーム」. With 「の」 after it, it
    /// only says whose: 「自分の上司」.
    fn stands_alone(&self, text: &Text, at: usize, length: usize) -> bool {
        let Text {
            chars: text,
            breaks,
        } = text;
        let before = at.checked_sub(1).filter(|_| !breaks.contains(&at));
        let is_begun = before.is_some_and(|i| {
            let (before, first) = (text[i], text[at]);
            is_kanji(before) && is_kanji(first)
                || is_katakana(before) && is_katakana(first)
                || is_hiragana(before) && is_hiragana(first) && !"とやがはの".contains(before)
        });
        if is_begun && self.shown != EVERYONE {
            return false;
        }
        let rest: String = text[at + length..].iter().collect();
        let titles = TITLES.iter().chain(&HONORIFICS);
        let title = titles
            .filter(|t| rest.starts_with(**t))
            .max_by_key(|t| t.len());
        if rest[title.map_or(0, |t| t.len())..].starts_with('の') {
            return false;
        }
        if self.shown == EVERYONE && title.is_some_and(|t| TITLES.contains(t)) {
            return false;
        }
        if breaks.contains(&(at + length)) {
            return true;
        }
        let Some(after) = rest.chars().next().filter(|_| title.is_none()) else {
            return true;
        };
        let last = text[at + length - 1];
        let goes_on = is_katakana(last) && is_katakana(after)
            || is_kanji(last) && is_kanji(after)
            || is_hiragana(last)
                && is_hiragana(after)
                && !PARTICLES.iter().any(|p| rest.starts_with(p));
        !goes_on
    }
}

fn latin_words(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric() || is_japanese(c));
    words.filter(|w| !w.is_empty()).map(String::from).collect()
}

/// What is outside of the brackets and what is in them, if there are any.
fn around_brackets(text: &str) -> Option<(String, String)> {
    let (mut outside, mut inside, mut depth) = (String::new(), String::new(), 0);
    for c in text.chars() {
        match c {
            '(' | '[' | '【' => depth += 1,
            ')' | ']' | '】' => {
                depth = i32::max(depth - 1, 0);
                outside.push(' ');
                inside.push(' ');
            }
            _ if depth == 0 => outside.push(c),
            _ => inside.push(c),
        }
    }
    text.contains(['(', '[', '【']).then_some((outside, inside))
}

/// Which of the [`latin_words`] have nothing but a space, or a mark inside of names, before them.
fn words_that_go_on(text: &str) -> HashSet<usize> {
    let (mut found, mut count) = (HashSet::new(), 0);
    let (mut is_inside, mut is_apart) = (false, true);
    for c in text.chars() {
        if c.is_alphanumeric() && !is_japanese(c) {
            if !is_inside {
                if !is_apart {
                    found.insert(count);
                }
                count += 1;
            }
            (is_inside, is_apart) = (true, false);
        } else {
            is_inside = false;
            is_apart |= !c.is_whitespace() && !".-'’".contains(c);
        }
    }
    found
}

fn is_japanese(c: char) -> bool {
    is_kanji(c) || is_katakana(c) || is_hiragana(c)
}

fn is_hiragana(c: char) -> bool {
    ('ぁ'..='ゖ').contains(&c)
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
            let mut people = owners.find(owner, "r1").people;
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
                ("自分の上司", &[]),
                ("self-service team", &["everyone"]),
                ("Me and Leo", &["self"]),
                ("self", &["self"]),
                ("James", &[]),
                ("全員", &["everyone"]),
                ("参加者全員", &["everyone"]),
                ("皆さん", &["everyone"]),
                ("皆様", &["everyone"]),
                ("みなさん", &["everyone"]),
                ("皆川さん", &[]),
                ("鈴木健一", &[]),
                ("健一さん", &[]),
                ("みなみさん", &[]),
                ("デザインチーム", &["everyone"]),
                ("プロジェクトメンバー", &["everyone"]),
                ("Participants", &["everyone"]),
                ("各自", &["everyone"]),
                ("The whole team", &["everyone"]),
                ("Team lead", &[]),
                ("チームリーダー", &[]),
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
                ("田中さんの上司", &[]),
                ("チームの田中", &["田中一郎"]),
                ("J. Jones", &[]),
                ("Smith, John and Kim", &["Smith, John", "Kim"]),
                ("Kim and/or John", &["Smith, John", "Kim"]),
                ("KIM; Lee", &["Kim"]),
                ("Kimberly", &[]),
                ("スミス・田中", &["J・スミス", "田中一郎"]),
                ("ゴールドスミス", &[]),
                ("スミスマネージャー", &["J・スミス"]),
                ("林さん", &["林 太郎"]),
                ("林部長", &["林 太郎"]),
                ("林様", &["林 太郎"]),
                ("小林", &[]),
                ("林田", &[]),
                ("佐々木", &["佐々木"]),
                ("R&D", &[]),
                ("全員（田中以外）", &[]),
                ("Everyone except Kim", &[]),
                ("Kim’s assistant", &[]),
                ("John Smith's team and Kim", &["Kim"]),
                ("デザインチームの田中さん", &["田中一郎"]),
                ("Kim (Design team)", &["Kim"]),
                ("Both Kim and 佐々木", &["Kim", "佐々木"]),
                ("佐々木 田中", &["佐々木", "田中一郎"]),
                ("田中部長 佐々木課長", &["田中一郎", "佐々木"]),
                ("営業部 田中", &["田中一郎"]),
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
        // A longer name from elsewhere does not hide the people of this recording.
        let speakers = [
            ("r1", "S1", "Sam"),
            ("r1", "S2", "Lee"),
            ("r1", "S3", "田中"),
            ("r2", "S1", "Sam Lee"),
            ("r2", "S2", "田中さん"),
        ];
        check(
            &speakers,
            &[
                ("Sam, Lee", &["Sam Lee", "Sam", "Lee"]),
                ("田中さん", &["田中"]),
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

    #[test]
    fn additions_to_a_name_mean_nobody() {
        let speakers = [
            ("r1", "S1", "Dr. Kim"),
            ("r1", "S2", "Ann (Sales)"),
            ("r1", "S3", "さとうさん"),
            ("r1", "S4", "佐藤 花子（営業）"),
            ("r1", "S5", "久保"),
            ("r1", "S6", "まり"),
            ("r1", "S7", "みな"),
        ];
        check(
            &speakers,
            &[
                ("Dr. Lee", &[]),
                ("Dr. Kim", &["Dr. Kim"]),
                ("Sales team", &["everyone"]),
                ("Ann", &["Ann (Sales)"]),
                ("さとう", &["さとうさん"]),
                ("花子", &["佐藤 花子（営業）"]),
                ("大久保さん", &[]),
                ("久保田さん", &[]),
                ("ひまりさん", &[]),
                ("久保さん", &["久保"]),
                ("まりこさん", &[]),
                ("まりとみな", &["まり", "みな"]),
            ],
        );
    }

    #[test]
    fn brackets_and_dots_do_not_make_two_people_of_one() {
        let speakers = [
            ("r1", "S1", "サム・ジョーンズ"),
            ("r1", "S2", "リー・スミス"),
            ("r1", "S3", "田中 営業"),
            ("r1", "S4", "鈴木"),
        ];
        check(
            &speakers,
            &[
                ("鈴木（営業）", &["鈴木"]),
                ("デザインチーム（鈴木、田中）", &["鈴木", "田中 営業"]),
                ("鈴木（営業）、サム", &["鈴木", "サム・ジョーンズ"]),
            ],
        );
        let own =
            |(r, id, name): &(&str, &str, &str)| (r.to_string(), id.to_string(), name.to_string());
        let owners = Owners::new(&speakers.iter().map(own).collect::<Vec<_>>());
        assert!(!owners.find("サム・スミス", "r1").is_clear);
        assert!(owners.find("サム・ジョーンズ", "r1").is_clear);
        assert!(owners.find("サム、スミス", "r1").is_clear);
        assert!(owners.find("田中 営業・鈴木", "r1").is_clear);
        assert!(owners.find("自分・鈴木", "r1").is_clear);
    }

    #[test]
    fn owners_in_brackets_are_found_after_a_team_or_somebody_from_elsewhere() {
        let speakers = [
            ("r1", "S1", "鈴木"),
            ("r1", "S2", "佐藤"),
            ("r1", "S3", "田中"),
            ("r2", "S1", "山田 営業"),
        ];
        check(
            &speakers,
            &[
                ("営業（鈴木）", &["山田 営業", "鈴木"]),
                ("田中チーム（鈴木、佐藤）", &["田中", "鈴木", "佐藤"]),
                ("田中グループ（鈴木さん、佐藤）", &["田中", "鈴木", "佐藤"]),
                ("田中 (with me)", &["田中", "self"]),
                ("鈴木（営業）", &["鈴木"]),
            ],
        );
    }

    #[test]
    fn a_name_can_be_the_beginning_of_a_longer_one_elsewhere() {
        let own = |(r, name): &(&str, &str)| (r.to_string(), name.to_string(), name.to_string());
        let speakers = [
            ("r1", "Sam Lee"),
            ("r2", "Sam Lee Park"),
            ("r1", "サム・リー"),
            ("r2", "サム・リー・パーク"),
            ("r1", "田中（営業）"),
            ("r2", "田中 一郎"),
            ("r1", "Kim (Sales)"),
        ];
        let owners = Owners::new(&speakers.iter().map(own).collect::<Vec<_>>());
        for owner in [
            "Sam Lee",
            "サム・リー",
            "田中（営業）",
            "Sam Lee and Kim",
            "サム・リーさん",
        ] {
            assert!(!owners.find(owner, "r1").is_clear, "{owner}");
        }
        assert!(owners.find("Kim (Sales)", "r1").is_clear);
    }

    #[test]
    fn an_owner_is_clear_when_nobody_else_can_be_meant() {
        let own = |(r, name): &(&str, &str)| (r.to_string(), name.to_string(), name.to_string());
        let speakers = [
            ("r1", "Sam Smith"),
            ("r1", "Lee Park"),
            ("r1", "佐藤 花子"),
            ("r1", "田中"),
            ("r1", "森田"),
            ("r2", "Sam Lee"),
            ("r2", "Leo"),
        ];
        let owners = Owners::new(&speakers.iter().map(own).collect::<Vec<_>>());
        let clear = [
            "Sam Smith and Lee Park",
            "Me",
            "自分、田中さん",
            "佐藤、田中",
            "田中 と 佐藤",
            "田中部長と佐藤",
            "Both 田中/Park",
            "全員",
        ];
        for owner in clear {
            assert!(owners.find(owner, "r1").is_clear, "{owner}");
        }
        // Somebody with another name since, in other letters, or without one.
        let unclear = [
            "Sam and Sato",
            "Sam Jones",
            "Lee, Tanaka",
            "田中と鈴木",
            "Speaker 2",
            "Suzuki",
            "",
            "田中（営業チーム）",
            "自分と社長",
            "田中と部長",
            // A guess, and a name that somebody has only in another recording.
            "森さん",
            "Leo",
            // Also the "Sam Lee" of the other recording.
            "Sam",
            // Parts of two names can be one more name, and 「と」 the end of one.
            "Sam Park",
            "佐藤 田中",
            "田中と",
            "や田中",
            // Only the "Sam Lee" of the other recording is found.
            "Sam, Lee",
        ];
        for owner in unclear {
            assert!(!owners.find(owner, "r1").is_clear, "{owner}");
        }
        // The user's own name counts like others where only another recording has it, and 「田中」 can be the
        // 「田中さん」 of another recording.
        let speakers = [
            ("r2", SELF_SPEAKER_ID, "佐藤 花子"),
            ("r1", "S1", "斎藤 一郎"),
            ("r1", "S2", "田中さん"),
            ("r2", "S1", "田中"),
            ("r1", "S3", "Tanaka-san"),
            ("r2", "S2", "Tanaka"),
            ("r1", "S4", "花子"),
        ];
        let own =
            |(r, id, name): &(&str, &str, &str)| (r.to_string(), id.to_string(), name.to_string());
        let owners = Owners::new(&speakers.iter().map(own).collect::<Vec<_>>());
        for (owner, person) in [
            ("佐藤さん", SELF),
            ("田中さん", "田中さん"),
            ("田中", "田中さん"),
            ("Tanaka-san", "Tanaka-san"),
            ("花子", "花子"),
        ] {
            let found = owners.find(owner, "r1");
            assert_eq!(found.people, [person], "{owner}");
            assert!(!found.is_clear, "{owner}");
        }
    }
}
