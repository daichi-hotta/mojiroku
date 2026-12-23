//! Transcribe with Cohere Transcribe in the separate `mojiroku-stt` program (ADR-0066).
//!
//! The program has its own ggml, which would collide with Whisper's in one binary (ADR-0007).
//! This side finds the speech, sends it window by window and turns each answer into lines with
//! times on the original audio.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{concat_ranges, remap_segment, speech_ranges, switch_language_windows, TimeSpan};
use crate::error::{CoreError, Result};
use crate::schemas::{LanguageSwitch, Segment, Transcript};

const SAMPLES_PER_SEC: usize = 16_000;
/// The model decodes up to 35 s at once. Below that the program never cuts a window itself, which
/// can fall into a sentence.
const MAX_WINDOW: usize = 28 * SAMPLES_PER_SEC;
/// Speech without a pause is cut in the quietest block of this length.
const QUIET_BLOCK: usize = SAMPLES_PER_SEC / 10;
/// [`concat_ranges`] puts this much silence between two ranges.
const GAP: usize = SAMPLES_PER_SEC;
/// A pause this long starts a new line even without a full stop.
const LINE_PAUSE_MS: u64 = 1_500;

/// What a transcription through the program needs besides the audio.
pub struct HelperStt<'a> {
    pub exe: &'a Path,
    pub model_path: &'a Path,
    /// Without it, or when it fails, all of the audio counts as speech.
    pub vad_model_path: Option<&'a Path>,
    /// Where the user switched the language (Issue #355); empty = one language as asked.
    pub language_switches: &'a [LanguageSwitch],
}

impl HelperStt<'_> {
    pub fn transcribe(
        &self,
        pcm: &[f32],
        language: Option<&str>,
        on_pct: Option<&dyn Fn(i32)>,
    ) -> Result<Transcript> {
        let ranges = match self.vad_model_path.map(|vad| speech_ranges(vad, pcm)) {
            Some(Ok(ranges)) => ranges,
            Some(Err(error)) => {
                eprintln!("stt vad: failed, using all of the audio: {error}");
                vec![(0, pcm.len())]
            }
            None => vec![(0, pcm.len())],
        };
        let parts = match self.language_switches.is_empty() {
            true => vec![(0, pcm.len(), language)],
            false => switch_language_windows(&ranges, pcm.len(), self.language_switches),
        };

        let mut segments = Vec::new();
        let mut program = None;
        for &(start, end, language) in &parts {
            // The model has to be told the language: it often misses it on a short clip.
            let language = language
                .filter(|l| matches!(*l, "ja" | "en"))
                .ok_or_else(|| failed("the language must be ja or en"))?;
            let inside: Vec<_> = ranges
                .iter()
                .map(|r| (r.0.max(start), r.1.min(end)))
                .filter(|r| r.0 < r.1)
                .collect();
            for window in decode_windows(pcm, &inside) {
                crate::cancel::check()?;
                // Started only for audio with speech, because loading the model takes seconds.
                if program.is_none() {
                    program = Some(Program::start(self.exe, self.model_path)?);
                }
                let program = program.as_mut().expect("started above");
                transcribe_window(program, pcm, &window, language, &mut segments)?;
                if let (Some(cb), Some(last)) = (on_pct, window.last()) {
                    cb((last.1 as u64 * 100 / pcm.len().max(1) as u64) as i32);
                }
            }
        }
        if let Some(cb) = on_pct {
            cb(100);
        }
        Ok(Transcript {
            language: super::dominant_language(&parts),
            segments,
        })
    }
}

/// Transcribe one window. When the model stops early (it reached its length limit or repeated
/// itself), each half gets one more try, and what comes back then is kept: less than a window of
/// speech is at stake, and failing would cost the user the whole transcript.
fn transcribe_window(
    program: &mut Program,
    pcm: &[f32],
    window: &[(usize, usize)],
    language: &str,
    segments: &mut Vec<Segment>,
) -> Result<()> {
    let mut ask = |ranges: &[(usize, usize)]| {
        let (audio, map) = concat_ranges(pcm, ranges);
        program.ask(language, &audio).map(|answer| (answer, map))
    };
    let (answer, map) = ask(window)?;
    if !answer.incomplete {
        segments.extend(to_segments(&answer, &map));
        return Ok(());
    }
    for half in halves(pcm, window) {
        let (answer, map) = ask(&half)?;
        if answer.incomplete {
            eprintln!("stt helper: half of a window is still incomplete");
        }
        segments.extend(to_segments(&answer, &map));
    }
    Ok(())
}

/// The middle of the quietest [`QUIET_BLOCK`] between two samples.
fn quietest(pcm: &[f32], from: usize, to: usize) -> usize {
    let energy = |block: &[f32]| block.iter().map(|s| s * s).sum::<f32>();
    pcm[from..to]
        .as_chunks::<QUIET_BLOCK>()
        .0
        .iter()
        .enumerate()
        .min_by(|a, b| energy(a.1).total_cmp(&energy(b.1)))
        .map_or((from + to) / 2, |(i, _)| {
            from + i * QUIET_BLOCK + QUIET_BLOCK / 2
        })
}

/// Cut a window in two between its ranges, or a single range where its middle part is quietest.
fn halves(pcm: &[f32], window: &[(usize, usize)]) -> [Vec<(usize, usize)>; 2] {
    if let &[(start, end)] = window {
        let quarter = (end - start) / 4;
        let cut = quietest(pcm, start + quarter, end - quarter);
        return [vec![(start, cut)], vec![(cut, end)]];
    }
    let (first, second) = window.split_at(window.len() / 2);
    [first.to_vec(), second.to_vec()]
}

/// Group speech ranges into windows of up to [`MAX_WINDOW`]. A window that is full ends at the
/// longest pause of its second half, so that a cut rarely falls into a sentence. Speech that goes
/// on for longer without a pause is cut at a quiet place.
fn decode_windows(pcm: &[f32], ranges: &[(usize, usize)]) -> Vec<Vec<(usize, usize)>> {
    let ranges: Vec<(usize, usize)> = ranges
        .iter()
        .flat_map(|&(mut start, end)| {
            let mut parts = Vec::new();
            while end - start > MAX_WINDOW {
                let cut = quietest(pcm, start + MAX_WINDOW / 2, start + MAX_WINDOW);
                parts.push((start, cut));
                start = cut;
            }
            parts.push((start, end));
            parts
        })
        .collect();
    let mut windows = Vec::new();
    let mut first = 0;
    while first < ranges.len() {
        let mut length = ranges[first].1 - ranges[first].0;
        let mut end = first + 1;
        // Every place where the window could end: (the next range, the pause before it).
        let mut cuts = Vec::new();
        while let Some(next) = ranges.get(end) {
            let pause = next.0 - ranges[end - 1].1;
            if length >= MAX_WINDOW / 2 {
                cuts.push((end, pause));
            }
            length += GAP + next.1 - next.0;
            if length > MAX_WINDOW {
                break;
            }
            end += 1;
        }
        if end < ranges.len() {
            end = cuts.iter().max_by_key(|cut| cut.1).map_or(end, |cut| cut.0);
        }
        windows.push(ranges[first..end].to_vec());
        first = end;
    }
    windows
}

/// Where in `text` each word starts, with its times. A word that is not in the next few characters
/// is left out: the program loses a character of the word list now and then, never of the text.
fn place_words(text: &str, words: &[(String, i64, i64)]) -> Vec<(usize, u64, u64)> {
    const LOOK_AHEAD: usize = 24;
    let mut placed = Vec::new();
    let mut cursor = 0;
    for (word, start, end) in words {
        let word = word.trim();
        if word.is_empty() {
            continue;
        }
        let near = text[cursor..]
            .char_indices()
            .nth(LOOK_AHEAD + word.chars().count())
            .map_or(text.len(), |(i, _)| cursor + i);
        if let Some(at) = text[cursor..near].find(word) {
            let at = cursor + at;
            cursor = at + word.len();
            placed.push((at, (*start).max(0) as u64, (*end).max(0) as u64));
        }
    }
    placed
}

/// Byte positions right after each sentence, with the closing brackets that belong to it. A dot
/// ends one only before a space, so numbers and domain names stay whole.
fn sentence_ends(text: &str) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let mut end = at + c.len_utf8();
        let stops = match c {
            '。' | '！' | '？' | '!' | '?' => true,
            '.' => chars.peek().is_none_or(|(_, next)| next.is_whitespace()),
            _ => false,
        };
        if !stops {
            continue;
        }
        while let Some(&(at, c)) = chars.peek() {
            if !matches!(
                c,
                '」' | '』' | '）' | ')' | '"' | '”' | '。' | '！' | '？' | '!' | '?'
            ) {
                break;
            }
            end = at + c.len_utf8();
            chars.next();
        }
        ends.push(end);
    }
    ends
}

/// One line per sentence, and a new line at a long pause, with times on the original audio.
fn to_segments(answer: &Reply, map: &[TimeSpan]) -> Vec<Segment> {
    let text = answer.text.as_str();
    let (Some(first), Some(last)) = (map.first(), map.last()) else {
        return Vec::new();
    };
    let whole = (first.orig_start_ms, last.orig_start_ms + last.dur_ms);
    let words: Vec<(usize, u64, u64)> = place_words(text, &answer.words)
        .into_iter()
        .map(|(at, start, end)| {
            let (start, end) = remap_segment(map, start, end);
            (at, start, end)
        })
        .collect();

    let mut cuts = if words.is_empty() {
        Vec::new() // Without any time the lines could not be told apart.
    } else {
        sentence_ends(text)
    };
    cuts.extend(
        words
            .windows(2)
            .filter(|pair| pair[1].1.saturating_sub(pair[0].2) >= LINE_PAUSE_MS)
            // An opening bracket goes with the word after it.
            .map(|pair| {
                text[..pair[1].0]
                    .trim_end_matches(['「', '『', '（', '(', '"', '“'])
                    .len()
            }),
    );
    cuts.push(text.len());
    cuts.sort_unstable();
    cuts.dedup();

    let mut segments: Vec<Segment> = Vec::new();
    let mut from = 0;
    for to in cuts {
        let range = std::mem::replace(&mut from, to)..to;
        let line = text[range.clone()].trim();
        let mut timed = words.iter().filter(|w| range.contains(&w.0));
        // A line of punctuation alone belongs to the line before it.
        if !line.chars().any(char::is_alphanumeric) {
            if let Some(previous) = segments.last_mut() {
                previous.text.push_str(line);
            }
            continue;
        }
        let begin = segments.last().map_or(whole.0, |s| s.end_ms);
        let (start_ms, end_ms) = match timed.next() {
            Some(&(_, start, end)) => (start, timed.next_back().map_or(end, |w| w.2).max(start)),
            None if words.is_empty() => whole,
            None => (begin, begin),
        };
        segments.push(Segment {
            // insert_segments assigns idx by enumeration on save.
            idx: 0,
            start_ms,
            end_ms,
            text: line.to_string(),
            speaker_id: None,
        });
    }
    segments
}

fn failed(detail: impl std::fmt::Display) -> CoreError {
    CoreError::Model(format!("error.transcribe.helper_failed: {detail}"))
}

/// Any line the program writes.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Reply {
    error: Option<String>,
    text: String,
    /// Word or character, and its start and end in ms from the start of the window.
    words: Vec<(String, i64, i64)>,
    incomplete: bool,
}

/// The running program. It is stopped when this is dropped, and when the job is cancelled.
struct Program {
    child: Arc<Mutex<Child>>,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// Dropping it ends the thread that watches for a cancellation.
    _watch: Option<Sender<()>>,
}

impl Program {
    fn start(exe: &Path, model_path: &Path) -> Result<Self> {
        let mut command = Command::new(exe);
        command.arg(model_path);
        if std::env::var("MOJIROKU_WHISPER_CPU_ONLY").as_deref() == Ok("1") {
            command.arg("--cpu");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        let stdin = child.stdin.take().expect("piped");
        let stdout = BufReader::new(child.stdout.take().expect("piped"));
        let child = Arc::new(Mutex::new(child));
        // Loading and decoding block this thread, so another one waits for the cancel flag.
        let watch = crate::cancel::current().map(|flag| {
            let (sender, receiver) = channel::<()>();
            let child = Arc::clone(&child);
            std::thread::spawn(move || {
                while receiver.recv_timeout(Duration::from_millis(100))
                    == Err(RecvTimeoutError::Timeout)
                {
                    if flag.load(Ordering::Relaxed) {
                        stop(&child);
                        break;
                    }
                }
            });
            sender
        });
        let mut program = Self {
            child,
            stdin,
            stdout,
            _watch: watch,
        };
        program.reply()?; // The model is loaded.
        Ok(program)
    }

    fn ask(&mut self, language: &str, audio: &[f32]) -> Result<Reply> {
        let header = serde_json::json!({ "language": language, "samples": audio.len() });
        let mut request = format!("{header}\n").into_bytes();
        request.extend(audio.iter().flat_map(|sample| sample.to_le_bytes()));
        let sent = self
            .stdin
            .write_all(&request)
            .and_then(|()| self.stdin.flush());
        // When the program has stopped, its last line says why better than a broken pipe.
        self.reply().and_then(|reply| {
            sent.map_err(failed)?;
            Ok(reply)
        })
    }

    fn reply(&mut self) -> Result<Reply> {
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line);
        crate::cancel::check()?;
        if read.map_err(failed)? == 0 {
            return Err(failed("mojiroku-stt stopped"));
        }
        let reply: Reply = serde_json::from_str(&line).map_err(failed)?;
        match reply.error {
            Some(error) => Err(failed(error)),
            None => Ok(reply),
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        stop(&self.child);
    }
}

fn stop(child: &Mutex<Child>) {
    let mut child = child.lock().unwrap_or_else(|e| e.into_inner());
    // Both fail only when the program has ended already.
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    const SEC: usize = SAMPLES_PER_SEC;

    fn span(filtered: u64, original: u64, length: u64) -> TimeSpan {
        TimeSpan {
            filtered_start_ms: filtered,
            orig_start_ms: original,
            dur_ms: length,
        }
    }

    fn reply(text: &str, words: &[(&str, i64, i64)]) -> Reply {
        Reply {
            text: text.into(),
            words: words.iter().map(|w| (w.0.into(), w.1, w.2)).collect(),
            ..Default::default()
        }
    }

    fn lines(segments: &[Segment]) -> Vec<(&str, u64, u64)> {
        segments
            .iter()
            .map(|s| (s.text.as_str(), s.start_ms, s.end_ms))
            .collect()
    }

    #[test]
    fn a_full_window_ends_at_the_longest_pause_of_its_second_half() {
        // Pauses: 9 s after the first range (too early to cut), then 1, 3 and 1 s.
        let ranges = [
            (0, 6 * SEC),
            (15 * SEC, 21 * SEC),
            (22 * SEC, 26 * SEC),
            (29 * SEC, 35 * SEC),
            (36 * SEC, 46 * SEC),
        ];
        assert_eq!(
            decode_windows(&[0.0; 46 * SEC], &ranges),
            [ranges[..3].to_vec(), ranges[3..].to_vec()]
        );
    }

    #[test]
    fn speech_without_a_pause_is_cut_where_it_is_quietest() {
        // One minute of sound with a quiet moment at 20 s and at 41 s.
        let mut pcm = vec![0.5; 60 * SEC];
        let quiet = [
            20 * SEC..20 * SEC + 3 * QUIET_BLOCK,
            41 * SEC..41 * SEC + 3 * QUIET_BLOCK,
        ];
        for moment in quiet.clone() {
            pcm[moment].fill(0.01);
        }
        let windows = decode_windows(&pcm, &[(0, pcm.len())]);
        let &[[(0, first)], [(second, third)], [(fourth, end)]] =
            &windows.iter().map(|w| [w[0]]).collect::<Vec<_>>()[..]
        else {
            panic!("{windows:?}");
        };
        assert_eq!((first, third, end), (second, fourth, pcm.len()));
        assert!(
            quiet[0].contains(&first) && quiet[1].contains(&third),
            "{windows:?}"
        );

        let [before, after] = halves(&pcm, &[(10 * SEC, 30 * SEC)]);
        assert_eq!((before[0].0, after[0].1), (10 * SEC, 30 * SEC));
        assert_eq!(before[0].1, after[0].0);
        assert!(quiet[0].contains(&after[0].0));

        assert!(decode_windows(&pcm, &[]).is_empty());
        assert_eq!(decode_windows(&pcm, &[(5, 9)]), [[(5, 9)]]);
    }

    #[test]
    fn each_sentence_becomes_a_line_with_times_of_the_original_audio() {
        // The second range starts at 60 s of the recording and at 3 s of the window. The word list
        // misses 「の」, as the program's sometimes does.
        let map = [span(0, 10_000, 2_000), span(3_000, 60_000, 4_000)];
        let answer = reply(
            "今日の件です。「はい。」 次へ",
            &[
                ("今日", 100, 500),
                ("件", 700, 900),
                ("です", 900, 1_500),
                ("はい", 3_100, 3_500),
                ("次", 4_000, 4_200),
                ("へ", 4_200, 4_600),
            ],
        );
        assert_eq!(
            lines(&to_segments(&answer, &map)),
            [
                ("今日の件です。", 10_100, 11_500),
                ("「はい。」", 60_100, 60_500),
                ("次へ", 61_000, 61_600),
            ]
        );
    }

    #[test]
    fn a_long_pause_starts_a_new_line_without_a_full_stop() {
        let map = [span(0, 0, 1_000), span(2_000, 8_000, 1_000)];
        let answer = reply("well yes", &[("well", 100, 500), ("yes", 2_100, 2_500)]);
        assert_eq!(
            lines(&to_segments(&answer, &map)),
            [("well", 100, 500), ("yes", 8_100, 8_500)]
        );
    }

    #[test]
    fn a_dot_inside_a_number_or_a_name_does_not_end_a_line() {
        let text = "It is 6.5 on example.com. Good";
        let ends = sentence_ends(text);
        assert_eq!(ends, ["It is 6.5 on example.com.".len()]);
    }

    #[test]
    fn text_without_any_time_stays_one_line_and_nothing_stays_nothing() {
        let map = [span(0, 5_000, 1_000), span(2_000, 9_000, 1_000)];
        let answer = reply("One. Two.", &[]);
        assert_eq!(
            lines(&to_segments(&answer, &map)),
            [("One. Two.", 5_000, 10_000)]
        );
        assert!(to_segments(&reply("", &[]), &map).is_empty());
        assert!(to_segments(&reply(" 。", &[]), &map).is_empty());
    }

    /// A stand-in for `mojiroku-stt`: a shell script in place of the model, for `/bin/sh` to run.
    #[cfg(unix)]
    fn fake(name: &str, body: &str) -> std::path::PathBuf {
        let file = format!("mojiroku-stt-{name}-{}.sh", std::process::id());
        let script = std::env::temp_dir().join(file);
        std::fs::write(&script, body).unwrap();
        script
    }

    #[cfg(unix)]
    fn run(
        exe: &str,
        script: &Path,
        language: Option<&str>,
        switches: &[LanguageSwitch],
    ) -> Result<Transcript> {
        HelperStt {
            exe: Path::new(exe),
            model_path: script,
            vad_model_path: None,
            language_switches: switches,
        }
        .transcribe(&[0.0; 2 * SAMPLES_PER_SEC], language, None)
    }

    #[cfg(unix)]
    #[test]
    fn a_language_switch_sends_each_part_in_its_language() {
        // Repeats the language of each request as its text.
        let script = fake(
            "switch",
            r#"echo '{"ready":true}'
for part in 1 2; do
  IFS= read -r header
  head -c 64000 > /dev/null
  language=$(echo "$header" | cut -d'"' -f4)
  echo '{"text":"'$language'","words":[["'$language'",0,900]]}'
done"#,
        );
        let switches = [
            LanguageSwitch {
                at_ms: 0,
                language: "ja".into(),
            },
            LanguageSwitch {
                at_ms: 1_000,
                language: "en".into(),
            },
        ];
        let transcript = run("/bin/sh", &script, Some("ja"), &switches).unwrap();
        assert_eq!(
            lines(&transcript.segments),
            [("ja", 0, 900), ("en", 1_000, 1_900)]
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_incomplete_window_is_asked_again_in_halves() {
        let script = fake(
            "halves",
            r#"echo '{"ready":true}'
echo '{"text":"lost","words":[["lost",0,900]],"incomplete":true}'
echo '{"text":"first","words":[["first",0,400]]}'
echo '{"text":"second","words":[["second",0,400]],"incomplete":true}'
cat > /dev/null"#,
        );
        let transcript = run("/bin/sh", &script, Some("en"), &[]).unwrap();
        let texts: Vec<_> = transcript
            .segments
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(texts, ["first", "second"]);
        // The two halves of two seconds meet at a quiet place near the middle.
        assert!((500..=1_500).contains(&transcript.segments[1].start_ms));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_program_is_an_error_with_its_reason() {
        let refused = fake("refused", r#"echo '{"error":"no such model"}'; exit 1"#);
        let stopped = fake("stopped", "exit 3");
        for (exe, script, reason) in [
            ("/bin/sh", &refused, "no such model"),
            ("/bin/sh", &stopped, "stopped"),
            ("/nowhere/mojiroku-stt", &refused, "No such file"),
        ] {
            let error = run(exe, script, Some("ja"), &[]).unwrap_err().to_string();
            assert!(error.contains("error.transcribe.helper_failed"), "{error}");
            assert!(error.contains(reason), "{error}");
        }
        let error = run("/bin/sh", &refused, None, &[]).unwrap_err().to_string();
        assert!(error.contains("must be ja or en"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_stops_a_program_that_is_still_loading() {
        let script = fake("cancel", "exec sleep 60");
        let flag = Arc::new(AtomicBool::new(false));
        let _scope = crate::cancel::scope(Arc::clone(&flag));
        let started = std::time::Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            flag.store(true, Ordering::Relaxed);
        });
        assert!(matches!(
            run("/bin/sh", &script, Some("ja"), &[]),
            Err(CoreError::Cancelled)
        ));
        assert!(started.elapsed() < Duration::from_secs(20));
    }
}
