//! Speech recognition with whisper.cpp and whisper-rs.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
    WhisperVadContext, WhisperVadContextParams, WhisperVadParams,
};

use crate::error::{CoreError, Result};
use crate::schemas::{LanguageSwitch, Segment, Transcript};

pub mod helper;
mod pauses;
pub use pauses::cut_long_pauses;

const SAMPLE_RATE_F: f32 = 16_000.0;

/// Decoder choices measured by the public-audio evaluation harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodingStrategy {
    Greedy,
    BeamSearch5,
}

impl DecodingStrategy {
    fn sampling(self) -> SamplingStrategy {
        match self {
            Self::Greedy => SamplingStrategy::Greedy { best_of: 1 },
            Self::BeamSearch5 => SamplingStrategy::BeamSearch {
                beam_size: 5,
                patience: -1.0,
            },
        }
    }
}

/// Keep the file default conservative until measured gains justify the cost (Issue #77).
pub const FILE_DECODING: DecodingStrategy = DecodingStrategy::Greedy;

/// Opt-in language selection stored by Settings and queued jobs, never sent to Whisper.
pub const MIXED_LANGUAGE_MODE: &str = "mixed";

/// Resolve automatic mode before constructing decoder parameters so Whisper cannot
/// select an unsupported language. Explicit language choices do not run detection.
fn resolve_language(
    language: Option<&str>,
    detect: impl FnOnce() -> Result<Vec<f32>>,
) -> Result<&str> {
    match language {
        None | Some("" | "auto") => select_meeting_language(&detect()?),
        Some(language) => Ok(language),
    }
}

fn select_meeting_language(probabilities: &[f32]) -> Result<&'static str> {
    let probability = |language| {
        whisper_rs::get_lang_id(language)
            .and_then(|id| probabilities.get(id as usize))
            .copied()
            .filter(|p| p.is_finite() && *p >= 0.0 && *p <= 1.0)
            .ok_or_else(|| CoreError::Model("Invalid speech language probabilities".into()))
    };
    let japanese = probability("ja")?;
    let english = probability("en")?;
    if japanese == 0.0 && english == 0.0 {
        return Err(CoreError::Model(
            "No Japanese or English language evidence".into(),
        ));
    }
    Ok(if japanese > english { "ja" } else { "en" })
}

/// Largest term prompt: `whisper_n_text_ctx / 2 - 1`, so the prompt is never cut (ADR-0059).
const MAX_TERM_TOKENS: usize = 223;

/// Turn control characters, such as a pasted tab or line break, into one space, and drop the
/// terms that are empty after that. Other spaces stay as typed, full-width ones included.
fn clean_terms(terms: &[String]) -> Vec<String> {
    terms
        .iter()
        .map(|term| {
            term.split(|c: char| c.is_control())
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|term| !term.is_empty())
        .collect()
}

/// Take whole terms from the top of the list, leaving out each one that would take the text
/// over `limit`, which is at most [`MAX_TERM_TOKENS`]. Returns how many terms are in the text, and
/// its tokens.
///
/// Each term is tokenized alone, with its separator: whisper.cpp's tokenizer gets much slower
/// with the length of a Japanese text, and live captions run this every few seconds.
fn select_term_tokens<T>(
    terms: &[String],
    language: &str,
    limit: usize,
    mut tokenize: impl FnMut(&str) -> Result<Vec<T>>,
) -> Result<(usize, Vec<T>)> {
    let separator = if language == "ja" { "、" } else { ", " };
    let mut tokens = Vec::new();
    let mut used = 0;
    for term in terms {
        if tokens.len() == limit {
            break;
        }
        // Not a term but a pasted text. Tokenizing it could take seconds.
        if term.chars().count() > limit {
            continue;
        }
        let term_tokens = if used == 0 {
            tokenize(term)?
        } else {
            tokenize(&format!("{separator}{term}"))?
        };
        if tokens.len() + term_tokens.len() > limit {
            continue;
        }
        tokens.extend(term_tokens);
        used += 1;
    }
    Ok((used, tokens))
}

fn configure_decoder<'a, 'b>(
    params: &mut FullParams<'a, 'b>,
    language: &'a str,
    term_tokens: &'b [std::os::raw::c_int],
) {
    params.set_language(Some(language));
    // no_context clears history only when full() starts. The bundled whisper.cpp still
    // feeds decoded text into subsequent audio windows, allowing a mistaken phrase to
    // reinforce itself for the rest of a recording. Disable that rolling prompt too.
    // This keeps every window conditioned on its audio (ADR-0032).
    if term_tokens.is_empty() {
        params.set_n_max_text_ctx(0);
        return;
    }
    // carry_initial_prompt (vendored default) puts the terms before every window. Decoded
    // text gets n_max_text_ctx - terms - 1 tokens, which is zero here (ADR-0059).
    params.set_tokens(term_tokens);
    params.set_n_max_text_ctx(term_tokens.len() as i32 + 1);
}

/// Whisper continues in the style of the text before the audio, here with punctuation. Without it many
/// Japanese recordings come without a single full stop (ADR-0069).
fn punctuated_text(language: &str) -> &'static str {
    match language {
        "ja" => "次の文章には、句読点を付けます。",
        _ => "The next text has commas, and full stops.",
    }
}

/// What follows the terms in the text before the audio. After a list that just stops, Whisper leaves out the
/// full stops in its own text too.
fn after_terms(language: &str, terms: bool, punctuate: bool) -> String {
    let stop = match (terms, language) {
        (false, _) => "",
        (true, "ja") => "。",
        (true, _) => ". ",
    };
    let sentence = if punctuate {
        punctuated_text(language)
    } else {
        ""
    };
    format!("{stop}{sentence}").trim_end().to_string()
}

fn letters(text: &str) -> Vec<char> {
    let text = text.chars().filter(|c| c.is_alphanumeric());
    text.flat_map(char::to_lowercase).collect()
}

/// Whether Whisper wrote the text before the audio, or a part of it, and not what was said. For two
/// seconds of Japanese it wrote 「詳しくは、句読点を付けます。」 or only 「次の文章は、」, and in place of
/// two sentences 「次の文章は、読点を付けます。」.
fn echoes(text: &str, language: &str) -> bool {
    let (text, before) = (letters(text), letters(punctuated_text(language)));
    let pairs = text.iter().zip(&before);
    let same_start = pairs.take_while(|(a, b)| a == b).count();
    // The longest part that both have.
    let same = (0..text.len())
        .flat_map(|i| (0..before.len()).map(move |j| (i, j)))
        .map(|(i, j)| {
            let pairs = text[i..].iter().zip(&before[j..]);
            pairs.take_while(|(a, b)| a == b).count()
        })
        .max()
        .unwrap_or(0);
    // People say 「気を付けます」 too, so a short part counts only at the start.
    let (short, long) = if language == "ja" { (4, 8) } else { (9, 18) };
    // Almost all of it in the same order, with a few letters left out. Without 「読点」 it is an everyday
    // sentence: 「次に点を付けます。」
    let nearly_all = text.len() >= long
        && text.windows(2).any(|pair| pair == ['読', '点'])
        && in_order(&text, &before) * 10 >= text.len() * 9;
    same >= long || same_start >= short && same_start * 2 >= text.len() || nearly_all
}

/// Whether to transcribe a line of a long recording again, because it echoes the text before the audio. For a
/// sound of less than a second Whisper would make up a sentence then.
fn is_echo(segment: &Segment, speech_ms: &[(u64, u64)], language: &str) -> bool {
    let padding = 2.0 * VAD_PAD_MS as f32 / 1000.0;
    echoes(&segment.text, language) && speech_secs_in(segment, speech_ms) - padding >= SHORTEST_ECHO
}

/// Whether a second transcript of such a line has as much as was said beside the echo.
fn replaces_echo(old: &Segment, new: &[Segment], language: &str) -> bool {
    let old = letters(&old.text);
    let beside = old.len() - in_order(&old, &letters(punctuated_text(language)));
    count_letters(new) >= beside.max(1)
}

/// How many letters both texts have in the same order.
fn in_order(a: &[char], b: &[char]) -> usize {
    let mut row = vec![0; b.len() + 1];
    for x in a {
        let mut diagonal = 0;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = match x == y {
                true => diagonal + 1,
                false => above.max(row[j]),
            };
            diagonal = above;
        }
    }
    row[b.len()]
}

/// The encoder positions for a few seconds of audio, 50 for a second. Whisper always encodes 30 seconds,
/// also for one word. A window of 10 seconds takes a third of the time. A shorter one, or one that ends
/// right after the speech, made Whisper repeat whole sentences.
///
/// In the short window Whisper makes up a sentence for a reply such as 「うんうん」 (ADR-0073). Live
/// captions are full of them, and nobody waits for a single one. Somebody who dictates does wait, and
/// rarely says so little. `speech_secs` is without the pauses, because several replies often follow
/// each other.
fn short_window(
    samples: usize,
    speech_secs: f32,
    live_captions: bool,
) -> Option<std::os::raw::c_int> {
    const REPLY: f32 = 3.5;
    const LONGEST: usize = 8 * 16_000;
    let reply = live_captions && speech_secs <= REPLY;
    (samples <= LONGEST && !reply).then_some(512)
}

/// How sure Whisper was of each part of its text. Times and other marks have numbers after `end`.
fn text_logprobs(state: &WhisperState, end: std::os::raw::c_int) -> Vec<f32> {
    let mut logprobs = Vec::new();
    for segment in state.as_iter() {
        let tokens = (0..segment.n_tokens()).filter_map(|i| segment.get_token(i));
        let tokens = tokens.map(|token| token.token_data());
        logprobs.extend(
            tokens
                .filter(|token| token.id < end)
                .map(|token| token.plog),
        );
    }
    logprobs
}

/// Whether Whisper itself does not believe what it wrote. In the short window that was nonsense, such
/// as Chinese characters in an English sentence. Whisper uses the same limit to try again, but it does
/// so in the same window. No text at all is not unsure: a second try only made something up.
fn is_unsure(logprobs: &[f32]) -> bool {
    const LIMIT: f32 = -1.0;
    !logprobs.is_empty() && logprobs.iter().sum::<f32>() / (logprobs.len() as f32) < LIMIT
}

/// Whether a transcript is so short for its audio, or repeats so much, that Whisper cannot have
/// written what was said. With a text before the audio this happens now and then: it wrote one line
/// about subtitles for 15 seconds of speech, or a sentence twice.
fn went_astray(segments: &[Segment], speech_secs: f32, language: &str) -> bool {
    let slowest = if language == "ja" { 2.0 } else { 4.0 };
    // A single word can take a second.
    let too_short = speech_secs > 4.0 && (count_letters(segments) as f32) < speech_secs * slowest;
    too_short || repeats_itself(segments)
}

/// Whether the same words come again and again, more often than people say them.
fn repeats_itself(segments: &[Segment]) -> bool {
    repeated_letters(segments) > 0
}

/// How many letters only repeat what stands before them.
fn repeated_letters(segments: &[Segment]) -> usize {
    // People say "Thank you. Thank you." too.
    const SAID_TWICE: usize = 20;
    const SAID_THREE_TIMES: usize = 8;
    let text: Vec<char> = segments
        .iter()
        .flat_map(|segment| segment.text.chars())
        .filter(|c| c.is_alphanumeric())
        .collect();
    let repeated = (SAID_THREE_TIMES..=text.len() / 2).map(|len| {
        let enough = if len < SAID_TWICE { 2 * len } else { len };
        let same = text.iter().zip(&text[len..]).scan(0, |same, (a, b)| {
            *same = if a == b { *same + 1 } else { 0 };
            Some(*same)
        });
        same.max().filter(|same| *same >= enough).unwrap_or(0)
    });
    repeated.max().unwrap_or(0)
}

/// Transcription engine interface.
pub trait SttEngine {
    /// Transcribe mono 16 kHz f32 PCM with a language hint.
    fn transcribe(&self, pcm16k_mono: &[f32], language: Option<&str>) -> Result<Transcript>;
}

fn count_letters(segments: &[Segment]) -> usize {
    let text = segments.iter().flat_map(|segment| segment.text.chars());
    text.filter(|c| c.is_alphanumeric()).count()
}

/// Whether the first of two transcripts of a short recording has a sentence that the second one left out.
/// Two tries at the same words differ by a few letters.
fn has_a_sentence_more(new: &Transcript, old: &Transcript) -> bool {
    count_letters(&new.segments) * 5 >= count_letters(&old.segments) * 6
}

/// Whether a second transcript of a part that misses letters, or repeats itself, is better. Two tries at
/// the same words differ by a few letters. For laughter or music Whisper makes up a short phrase, or
/// repeats one.
fn is_better(old: &Segment, missing: usize, new: &[Segment]) -> bool {
    let old = std::slice::from_ref(old);
    let letters = count_letters(old);
    let enough = match repeated_letters(old) {
        0 => letters + missing / 2,
        // What was really said can be shorter than what was made up.
        repeated => (letters - repeated).div_ceil(2),
    };
    count_letters(new) >= enough && !repeats_itself(new)
}

/// The segments, with an empty one for each time between them that has no text.
fn with_gaps(segments: Vec<Segment>, end_ms: u64) -> Vec<Segment> {
    let mut filled = Vec::with_capacity(segments.len());
    let mut done_ms = 0;
    let gap = |start_ms, end_ms| Segment {
        idx: 0,
        start_ms,
        end_ms,
        text: String::new(),
        speaker_id: None,
    };
    for segment in segments {
        if segment.start_ms > done_ms {
            filled.push(gap(done_ms, segment.start_ms));
        }
        done_ms = done_ms.max(segment.end_ms);
        filled.push(segment);
    }
    if end_ms > done_ms {
        filled.push(gap(done_ms, end_ms));
    }
    filled
}

/// How long somebody talks during a segment.
fn speech_secs_in(segment: &Segment, speech_ms: &[(u64, u64)]) -> f32 {
    let shared = speech_ms.iter().map(|&(start, end)| {
        let end = end.min(segment.end_ms);
        end.saturating_sub(start.max(segment.start_ms))
    });
    shared.sum::<u64>() as f32 / 1000.0
}

/// For each segment, how many letters are missing if so much was said without any text for it that a
/// sentence must be lost. How fast people talk comes from the segments with text.
fn lost_letters(segments: &[Segment], speech_ms: &[(u64, u64)]) -> Vec<Option<usize>> {
    let secs = |segment: &Segment| speech_secs_in(segment, speech_ms);
    let written_secs: f32 = segments
        .iter()
        .filter(|segment| !segment.text.is_empty())
        .map(secs)
        .sum();
    let letters_per_sec = count_letters(segments) as f32 / written_secs;
    let missing = |segment| {
        let written = count_letters(std::slice::from_ref(segment)) as f32 / letters_per_sec;
        let missing_secs = secs(segment) - written;
        (missing_secs > LOST_SENTENCE).then_some((missing_secs * letters_per_sec) as usize)
    };
    segments.iter().map(missing).collect()
}

/// What one Whisper call wrote.
struct Decoded {
    transcript: Transcript,
    /// Whether Whisper was asked for punctuation.
    punctuated: bool,
    /// For a dictation or a short recording, whether the text cannot be what was said.
    astray: bool,
    /// For a short recording, whether a sentence can be missing.
    sparse: bool,
    /// Where somebody talks, from start to end. Empty when the voice detection did not run.
    speech_ms: Vec<(u64, u64)>,
    /// The same without the padding.
    talk_ms: TalkTimes,
}

/// Where somebody talks in a recording, from start to end in ms. Empty when nobody looked.
pub type TalkTimes = Vec<(u64, u64)>;

/// Load Whisper once and reuse it.
pub struct WhisperStt {
    ctx: WhisperContext,
    /// Optional Silero ggml model to remove silence.
    vad_model_path: Option<PathBuf>,
    require_vad: bool,
    /// Names and jargon given to Whisper before every audio window (ADR-0059).
    terms: Vec<String>,
    /// Where the user switched the language (Issue #355); empty = one language as asked.
    language_switches: Vec<LanguageSwitch>,
    dictation: bool,
    live_captions: bool,
    whole_recordings: bool,
}

impl WhisperStt {
    /// Load with GPU/Metal enabled by default.
    pub fn load<P: AsRef<Path>>(model_path: P, vad_model_path: Option<PathBuf>) -> Result<Self> {
        // Suppress verbose per-token logs that stall long recordings.
        whisper_rs::install_logging_hooks();

        // Hosted macOS CI has a virtual GPU. Keep Metal enabled on users' Macs by default.
        let cpu_only = std::env::var("MOJIROKU_WHISPER_CPU_ONLY").as_deref() == Ok("1");
        let path = model_path.as_ref().to_string_lossy();
        let load = |gpu: bool| -> Result<WhisperContext> {
            let mut cparams = WhisperContextParameters::default();
            cparams.use_gpu(gpu);
            // Catch C++ exceptions during model loading.
            crate::ffi_guard::guard("whisper モデルのロード", || {
                let ctx = WhisperContext::new_with_params(path.as_ref(), cparams)?;
                if gpu && cfg!(feature = "vulkan") {
                    // The working memory must fit on the graphics card as well.
                    ctx.create_state()?;
                }
                Ok(ctx)
            })?
            .map_err(|e: whisper_rs::WhisperError| CoreError::Model(format!("whisper load: {e:?}")))
        };
        let ctx = match load(!cpu_only) {
            // The graphics card of a PC can be too small. Slow is better than no text.
            Err(e) if !cpu_only && cfg!(feature = "vulkan") => {
                eprintln!("whisper: not on the graphics card: {e}");
                load(false)?
            }
            loaded => loaded?,
        };
        Ok(Self {
            ctx,
            vad_model_path,
            require_vad: false,
            terms: Vec::new(),
            language_switches: Vec::new(),
            dictation: false,
            live_captions: false,
            whole_recordings: false,
        })
    }

    /// Write punctuation, because nobody corrects the text of a dictation, and be quick with a short
    /// one, because somebody waits for it (ADR-0065).
    pub fn for_dictation(mut self) -> Self {
        self.dictation = true;
        self
    }

    /// Be quick with a few seconds of speech, because two tracks share the time (ADR-0073).
    pub fn for_live_captions(mut self) -> Self {
        self.live_captions = true;
        self
    }

    /// The audio ends where people stop talking, so Whisper may finish its last sentence. Live captions
    /// end in the middle of one: there it made up the rest (ADR-0059). So only here Japanese is asked for
    /// punctuation (ADR-0069). There is also time to transcribe a part again that lost a sentence
    /// (ADR-0068).
    pub fn for_whole_recordings(mut self) -> Self {
        self.whole_recordings = true;
        self
    }

    /// Require successful VAD on every call, including after a cached file is removed.
    /// Live workers use this when admitting quiet tails that must not reach raw Whisper.
    pub fn with_required_vad(mut self) -> Self {
        self.require_vad = true;
        self
    }

    /// Give Whisper these terms before every audio window, as many as fit (ADR-0059).
    pub fn with_terms(mut self, terms: &[String]) -> Self {
        self.terms = clean_terms(terms);
        self
    }

    /// Where somebody talks, in ms, as Whisper will get it. `None` without a voice detection model.
    pub fn speech_ms(&self, pcm16k_mono: &[f32]) -> Result<Option<Vec<(u64, u64)>>> {
        let Some(vad) = &self.vad_model_path else {
            return Ok(None);
        };
        let ranges = speech_ranges(vad, pcm16k_mono)?;
        let in_ms = |(start, end): (usize, usize)| (start as u64 / 16, end as u64 / 16);
        Ok(Some(ranges.into_iter().map(in_ms).collect()))
    }

    /// Transcribe each part in the language the user switched to there (Issue #355).
    pub fn with_language_switches(mut self, switches: &[LanguageSwitch]) -> Self {
        self.language_switches = switches.to_vec();
        self
    }
}

impl SttEngine for WhisperStt {
    fn transcribe(&self, pcm16k_mono: &[f32], language: Option<&str>) -> Result<Transcript> {
        // Catch C++ exceptions during inference.
        crate::ffi_guard::guard("文字起こし (whisper)", || {
            self.transcribe_inner(pcm16k_mono, language, DecodingStrategy::Greedy, None)
                .map(|(transcript, _)| transcript)
        })?
    }
}

/// Borrowed context for Whisper progress callbacks.
struct ProgressCtx<'a> {
    cb: &'a dyn Fn(i32),
    last: std::cell::Cell<i32>,
}

/// Progress callback invoked by whisper.cpp.
///
/// Whisper calls this on the full() thread at chunk boundaries. ProgressCtx borrows data and uses
/// Cell, so switching to worker callbacks would introduce undefined behavior. Recheck on upgrades.
///
/// Never panic across extern "C". Unwinding aborts the process and ffi_guard handles only C++
/// exceptions (ADR-0021). Only emit progress here. Avoid indexing and unwrap.
unsafe extern "C" fn whisper_progress_trampoline(
    _ctx: *mut whisper_rs::WhisperSysContext,
    _state: *mut whisper_rs::WhisperSysState,
    progress: std::os::raw::c_int,
    user_data: *mut std::os::raw::c_void,
) {
    if user_data.is_null() {
        return;
    }
    let ctx = &*(user_data as *const ProgressCtx);
    if progress > ctx.last.get() {
        ctx.last.set(progress);
        (ctx.cb)(progress);
    }
}

/// Whisper cancellation callback (Issue #114).
///
/// ggml workers may call this. Read only thread-safe state.
///
/// Avoid set_abort_callback_safe in whisper-rs 0.16. Its trampoline misreads a boxed trait object
/// as a mutable concrete closure.
unsafe extern "C" fn whisper_abort_trampoline(user_data: *mut std::os::raw::c_void) -> bool {
    if user_data.is_null() {
        return false;
    }
    (*(user_data as *const std::sync::atomic::AtomicBool))
        .load(std::sync::atomic::Ordering::Relaxed)
}

impl WhisperStt {
    /// Report Whisper progress from 0 to 100 percent.
    pub fn transcribe_with_progress(
        &self,
        pcm16k_mono: &[f32],
        language: Option<&str>,
        on_pct: Option<&dyn Fn(i32)>,
    ) -> Result<Transcript> {
        self.transcribe_with_decoding(pcm16k_mono, language, FILE_DECODING, on_pct)
    }

    /// Explicit decoding for offline comparisons, with the same VAD and FFI protection.
    /// Live transcription uses `SttEngine::transcribe`, which always selects greedy.
    pub fn transcribe_with_decoding(
        &self,
        pcm16k_mono: &[f32],
        language: Option<&str>,
        decoding: DecodingStrategy,
        on_pct: Option<&dyn Fn(i32)>,
    ) -> Result<Transcript> {
        self.transcribe_with_talk_times(pcm16k_mono, language, decoding, on_pct)
            .map(|(transcript, _)| transcript)
    }

    /// The transcript, and with `cuts` its segments end where somebody stops talking for long.
    pub fn transcribe_to_pauses(
        &self,
        pcm16k_mono: &[f32],
        language: Option<&str>,
        cuts: bool,
    ) -> Result<Transcript> {
        let (mut transcript, talk_ms) =
            self.transcribe_with_talk_times(pcm16k_mono, language, DecodingStrategy::Greedy, None)?;
        if cuts {
            cut_long_pauses(&mut transcript, &talk_ms);
        }
        Ok(transcript)
    }

    /// The transcript, and what [`cut_long_pauses`] needs.
    pub fn transcribe_with_talk_times(
        &self,
        pcm16k_mono: &[f32],
        language: Option<&str>,
        decoding: DecodingStrategy,
        on_pct: Option<&dyn Fn(i32)>,
    ) -> Result<(Transcript, TalkTimes)> {
        crate::ffi_guard::guard("文字起こし (whisper)", || {
            self.transcribe_inner(pcm16k_mono, language, decoding, on_pct)
        })?
    }
}

impl WhisperStt {
    fn transcribe_inner(
        &self,
        pcm16k_mono: &[f32],
        language: Option<&str>,
        decoding: DecodingStrategy,
        on_pct: Option<&dyn Fn(i32)>,
    ) -> Result<(Transcript, TalkTimes)> {
        if language == Some(MIXED_LANGUAGE_MODE) || !self.language_switches.is_empty() {
            return self.transcribe_mixed_inner(pcm16k_mono, decoding, on_pct);
        }
        let require_vad = self.require_vad;
        let mut decoded =
            self.transcribe_punctuated(pcm16k_mono, language, decoding, on_pct, require_vad)?;
        let talk_ms = std::mem::take(&mut decoded.talk_ms);
        let transcript = self.with_lost_sentences(pcm16k_mono, decoded, decoding)?;
        Ok((transcript, talk_ms))
    }

    /// For a few seconds of speech Whisper now and then writes the text before the audio, nothing at all,
    /// or the same words twice. Then transcribe again without that text.
    fn transcribe_punctuated(
        &self,
        pcm: &[f32],
        language: Option<&str>,
        decoding: DecodingStrategy,
        on_pct: Option<&dyn Fn(i32)>,
        require_vad: bool,
    ) -> Result<Decoded> {
        let transcribe = |punctuate| {
            let on_pct = on_pct.filter(|_| punctuate);
            self.transcribe_single_inner(pcm, language, decoding, on_pct, require_vad, punctuate)
        };
        let decoded = transcribe(true)?;
        if !decoded.punctuated || !(decoded.astray || decoded.sparse) {
            return Ok(decoded);
        }
        let plain = transcribe(false)?;
        // Otherwise the speaker did say it twice, or talks that slowly.
        let nothing = self.whole_recordings && decoded.transcript.segments.is_empty();
        let better = !plain.astray
            && (decoded.astray || has_a_sentence_more(&plain.transcript, &decoded.transcript));
        Ok(if nothing || better { plain } else { decoded })
    }

    /// Now and then Whisper leaves out the first sentence of an audio window. Then there is a gap, or the
    /// segment of the second sentence lasts as long as both (Issue #448). Transcribe such a part
    /// again on its own, and keep the new text if it adds at least half of the missing letters.
    /// Or Whisper writes a sentence twice that nobody said. Then keep the new text if it does not
    /// repeat itself: otherwise the speaker did say it twice.
    /// Or it writes the text before the audio in place of what was said. Without that text before it, it
    /// writes such words only if the speaker did say them.
    fn with_lost_sentences(
        &self,
        pcm: &[f32],
        decoded: Decoded,
        decoding: DecodingStrategy,
    ) -> Result<Transcript> {
        let mut transcript = decoded.transcript;
        if !self.whole_recordings {
            return Ok(transcript);
        }
        let parts = with_gaps(transcript.segments, pcm.len() as u64 / 16);
        let lost = lost_letters(&parts, &decoded.speech_ms);
        let mut segments = Vec::with_capacity(parts.len());
        for (segment, missing) in parts.into_iter().zip(lost) {
            let twice = repeats_itself(std::slice::from_ref(&segment));
            let language = transcript.language.as_deref();
            let code = language.unwrap_or_default();
            let echo = decoded.punctuated && is_echo(&segment, &decoded.speech_ms, code);
            let Some(missing) = missing.or((twice || echo).then_some(0)) else {
                segments.push(segment);
                continue;
            };
            let end = (segment.end_ms as usize * 16).min(pcm.len());
            let part = &pcm[(segment.start_ms as usize * 16).min(end)..end];
            // The rest of the recording is worth more than this one part, so an exception from C++ must
            // not leave this loop either.
            let again = crate::ffi_guard::guard("文字起こし (whisper)", || {
                // Whisper makes up text for silence, so the voice detection has to run.
                match echo {
                    true => {
                        self.transcribe_single_inner(part, language, decoding, None, true, false)
                    }
                    false => self.transcribe_punctuated(part, language, decoding, None, true),
                }
            });
            let again = match again.and_then(|decoded| decoded) {
                Ok(decoded) => decoded,
                Err(error) => {
                    crate::cancel::check()?;
                    eprintln!("stt: could not transcribe a part again: {error}");
                    segments.push(segment);
                    continue;
                }
            };
            let before = count_letters(std::slice::from_ref(&segment));
            let found = again.transcript.segments;
            let after = count_letters(&found);
            // Counts only: the text can be private.
            eprintln!(
                "stt: a part of {:.1}s had {before} letters and missed {missing}, now {after}",
                pcm_secs(part)
            );
            // A text that repeats itself is still better than one that is too short for its speech.
            let better = match echo {
                true => !again.astray && replaces_echo(&segment, &found, code),
                false => !(twice && again.astray) && is_better(&segment, missing, &found),
            };
            if !better {
                segments.push(segment);
                continue;
            }
            segments.extend(found.into_iter().map(|mut found| {
                found.start_ms += segment.start_ms;
                found.end_ms += segment.start_ms;
                found
            }));
        }
        segments.retain(|segment| !segment.text.is_empty());
        transcript.segments = segments;
        Ok(transcript)
    }

    /// Transcribe window by window and move the times back onto the whole track. Mixed mode
    /// detects each window's language and needs VAD. With language switches (Issue #355) each
    /// window has the user's language, and without VAD ranges the cuts are at the switches.
    fn transcribe_mixed_inner(
        &self,
        pcm: &[f32],
        decoding: DecodingStrategy,
        on_pct: Option<&dyn Fn(i32)>,
    ) -> Result<(Transcript, TalkTimes)> {
        let switched = !self.language_switches.is_empty();
        let require_vad = self.require_vad || !switched;
        let vad = self.vad_model_path.as_ref();
        let ranges = match vad.map(|vad| vad_sample_ranges(&vad.to_string_lossy(), pcm)) {
            Some(Ok(ranges)) => ranges,
            Some(Err(error)) if require_vad => return Err(error),
            None if require_vad => return Err(CoreError::Model("VAD model is required".into())),
            _ => Vec::new(),
        };
        let windows = match switched {
            true => switch_language_windows(&ranges, pcm.len(), &self.language_switches),
            false => mixed_language_windows(&ranges, pcm.len())
                .into_iter()
                .map(|(start, end)| (start, end, None))
                .collect(),
        };
        let mut segments = Vec::new();
        let mut talk_ms = TalkTimes::new();
        if let Some(cb) = on_pct {
            cb(0);
        }
        for &(start, end, language) in &windows {
            let report = |pct| {
                if let Some(cb) = on_pct {
                    cb(window_progress(start, end, pcm.len(), pct));
                }
            };
            let callback = on_pct.map(|_| &report as &dyn Fn(i32));
            // A fresh decoding call re-detects language without restoring rolling text history.
            // The model is shared; each window's state and filtered PCM are dropped before the next.
            let window = &pcm[start..end];
            let decoded =
                self.transcribe_punctuated(window, language, decoding, callback, require_vad)?;
            let offset_ms = start as u64 / 16;
            let talks = decoded.talk_ms.iter();
            talk_ms.extend(talks.map(|(start, end)| (start + offset_ms, end + offset_ms)));
            let transcript = self.with_lost_sentences(window, decoded, decoding)?;
            for mut segment in transcript.segments {
                segment.start_ms += offset_ms;
                segment.end_ms += offset_ms;
                segments.push(segment);
            }
            report(100);
        }
        if let Some(cb) = on_pct {
            cb(100);
        }
        let transcript = Transcript {
            language: dominant_language(&windows),
            segments,
        };
        Ok((transcript, talk_ms))
    }

    fn transcribe_single_inner(
        &self,
        pcm16k_mono: &[f32],
        language: Option<&str>,
        decoding: DecodingStrategy,
        on_pct: Option<&dyn Fn(i32)>,
        require_vad: bool,
        punctuate: bool,
    ) -> Result<Decoded> {
        let mut state = self
            .ctx
            .create_state()
            .map_err(|e| CoreError::Model(format!("create_state: {e:?}")))?;

        // Run VAD separately to prevent hallucinations because state.full bypasses built-in VAD.
        //
        // When the VAD runs fine but finds no speech at all, the answer is an empty transcript.
        // Handing the raw (silent) PCM to whisper instead is exactly the case the VAD exists to
        // prevent: 60 s of digital silence came back as two hallucinated segments (ADR-0031).
        // One diagnostic line per transcription so a user running a dev build can report what the
        // VAD kept (same pattern as the meeting track offset line). Live transcription calls this
        // every 3.5 s with a tail of at most 14 s; printing there would flood the terminal that
        // `tauri dev` relays, so only whole-recording inputs (>= 30 s) print.
        let diag = pcm_secs(pcm16k_mono) >= 30.0;
        let (pcm, time_map): (Cow<[f32]>, Option<Vec<TimeSpan>>) = match &self.vad_model_path {
            Some(vad) => match vad_filter(&vad.to_string_lossy(), pcm16k_mono) {
                Ok((filtered, _)) if filtered.is_empty() => {
                    if diag {
                        eprintln!(
                            "stt vad: no speech found in {:.1}s, skipping whisper",
                            pcm_secs(pcm16k_mono)
                        );
                    }
                    let silence = Transcript {
                        language: language.map(|s| s.to_string()),
                        segments: Vec::new(),
                    };
                    return Ok(Decoded {
                        transcript: silence,
                        punctuated: false,
                        astray: false,
                        sparse: false,
                        speech_ms: Vec::new(),
                        talk_ms: Vec::new(),
                    });
                }
                Ok((filtered, map)) => {
                    if diag {
                        // kept = padded spans (VAD_PAD_MS on each side), so it runs above the raw
                        // Silero coverage; whisper input adds VAD_GAP_MS between spans on top.
                        let kept_ms: u64 = map.iter().map(|s| s.dur_ms).sum();
                        eprintln!(
                            "stt vad: {} spans, kept {:.0}% of {:.1}s incl. padding, whisper input {:.1}s",
                            map.len(),
                            kept_ms as f32 / 10.0 / pcm_secs(pcm16k_mono),
                            pcm_secs(pcm16k_mono),
                            pcm_secs(&filtered),
                        );
                    }
                    (Cow::Owned(filtered), Some(map))
                }
                Err(error) if require_vad => return Err(error),
                Err(error) => {
                    eprintln!("stt vad: filtering failed, using raw audio: {error}");
                    (Cow::Borrowed(pcm16k_mono), None)
                }
            },
            None if require_vad => {
                return Err(CoreError::Model("VAD model is required".into()));
            }
            None => (Cow::Borrowed(pcm16k_mono), None),
        };

        let selected_language = resolve_language(language, || {
            // Match Whisper's default thread cap. Native Auto already runs this encoder
            // pass; using its probability vector lets us restrict the winning language.
            let threads = std::thread::available_parallelism()
                .map(|count| count.get().min(4))
                .unwrap_or(1);
            // Detection consumes the first 30 seconds. Bound the extra mel preparation:
            // whisper-rs full() requires nonempty PCM and recomputes mel internally.
            let detection_pcm = &pcm[..pcm.len().min(30 * 16_000)];
            state
                .pcm_to_mel(detection_pcm, threads)
                .map_err(|e| CoreError::Model(format!("language mel: {e:?}")))?;
            let (_, probabilities) = state
                .lang_detect(0, threads)
                .map_err(|e| CoreError::Model(format!("language detection: {e:?}")))?;
            Ok(probabilities)
        })?;
        let tokenize = |text: &str| {
            // whisper.cpp returns a negative count when max_tokens is too small, and
            // whisper-rs 0.16 does not check it. A token is never shorter than one byte.
            self.ctx
                .tokenize(text, text.len() + 1)
                .map_err(|e| CoreError::Model(format!("tokenize terms: {e:?}")))
        };
        // English recordings come with punctuation anyway. Measured only on audio without silence, so a
        // recording gets the text only after the voice detection (ADR-0069).
        let recording = self.whole_recordings && selected_language == "ja" && time_map.is_some();
        let punctuated = punctuate && (self.dictation || recording);
        let ending = match punctuated || self.whole_recordings {
            true => tokenize(&after_terms(
                selected_language,
                !self.terms.is_empty(),
                punctuated,
            ))?,
            false => Vec::new(),
        };
        let limit = MAX_TERM_TOKENS - ending.len();
        let (used_terms, mut prompt) =
            select_term_tokens(&self.terms, selected_language, limit, tokenize)?;
        if diag && !self.terms.is_empty() {
            // Counts only: the terms can be names of people.
            eprintln!(
                "stt terms: using {used_terms} of {} terms, {} tokens",
                self.terms.len(),
                prompt.len()
            );
        }
        // Last, because the end of the prompt has the most influence. If no term fits, a recording
        // decodes as it does without terms.
        if punctuated || used_terms > 0 {
            prompt.extend(ending);
        }
        let mut params = FullParams::new(decoding.sampling());
        configure_decoder(&mut params, selected_language, &prompt);
        // Without the pauses that the voice detection leaves between two phrases.
        let speech_secs = match &time_map {
            Some(map) => map.iter().map(|span| span.dur_ms).sum::<u64>() as f32 / 1000.0,
            None => pcm_secs(&pcm),
        };
        let window = short_window(pcm.len(), speech_secs, self.live_captions)
            .filter(|_| self.live_captions || self.dictation && punctuated);
        if let Some(window) = window {
            params.set_audio_ctx(window);
        }
        params.set_translate(false);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);

        // Forward progress to on_pct.
        let progress_ctx = on_pct.map(|cb| ProgressCtx {
            cb,
            last: std::cell::Cell::new(-1),
        });
        if let Some(ctx) = &progress_ctx {
            // SAFETY: full calls back only on this thread before returning. The stack context
            // remains live throughout and Whisper does not use user_data afterward.
            unsafe {
                params.set_progress_callback(Some(whisper_progress_trampoline));
                params.set_progress_callback_user_data(
                    ctx as *const ProgressCtx as *mut std::os::raw::c_void,
                );
            }
        }

        // Install cancellation only when this thread has a flag (Issue #114).
        crate::cancel::check()?;
        let cancel_flag = crate::cancel::current();
        if let Some(flag) = &cancel_flag {
            // SAFETY: cancel_flag keeps its AtomicBool alive until full returns. The callback
            // only reads that atomic, even when called on another thread.
            unsafe {
                params.set_abort_callback(Some(whisper_abort_trampoline));
                params.set_abort_callback_user_data(
                    std::sync::Arc::as_ptr(flag) as *mut std::os::raw::c_void
                );
            }
        }

        // Keep progress_ctx alive as a named local.
        let full = state.full(params.clone(), &pcm);
        if full.is_err() {
            // Treat Whisper errors after an abort as cancellation.
            crate::cancel::check()?;
        }
        full.map_err(|e| CoreError::Model(format!("full: {e:?}")))?;
        if window.is_some() && is_unsure(&text_logprobs(&state, self.ctx.token_eot())) {
            params.set_audio_ctx(0);
            // In a state of its own, and an exception from C++ does not leave it either: if this fails, the
            // first text is better than none.
            let again = crate::ffi_guard::guard("文字起こし (whisper)", || {
                let mut again = self.ctx.create_state()?;
                again.full(params, &pcm).map(|_| again)
            });
            crate::cancel::check()?;
            if let Ok(Ok(again)) = again {
                state = again;
            }
        }
        drop(cancel_flag);

        // In a longer recording nothing is dropped or checked here: one bad audio window would not show. An echo is
        // replaced in `with_lost_sentences`.
        let short = self.dictation || self.whole_recordings && speech_secs < SHORT_RECORDING;

        let mut segments = Vec::new();
        let mut echo = false;
        for seg in state.as_iter() {
            let text = seg
                .to_str_lossy()
                .map(|c| c.into_owned())
                .unwrap_or_default();
            // Something that was said may stand beside it.
            if short && punctuated && echoes(&text, selected_language) {
                echo = true;
                continue;
            }
            // Whisper timestamps use centiseconds (10 ms).
            let mut start_ms = seg.start_timestamp().max(0) as u64 * 10;
            let mut end_ms = seg.end_timestamp().max(0) as u64 * 10;
            // Restore original timestamps after VAD.
            if let Some(map) = &time_map {
                (start_ms, end_ms) = remap_segment(map, start_ms, end_ms);
            }
            segments.push(Segment {
                // insert_segments assigns idx by enumeration on save.
                idx: 0,
                start_ms,
                end_ms,
                text: text.trim().to_string(),
                speaker_id: None,
            });
        }

        // Nothing but the text before the audio, for a short sound, is a cough. Without that text
        // Whisper would write "Thank you." for it (ADR-0031).
        let total_ms = pcm16k_mono.len() as u64 / 16;
        let talk_ms = time_map
            .as_ref()
            .map(|map| without_padding(map, total_ms))
            .unwrap_or_default();
        let sound_secs = match &time_map {
            Some(_) => talk_ms.iter().map(|(start, end)| end - start).sum::<u64>() as f32 / 1000.0,
            None => speech_secs,
        };
        let cough = echo && segments.is_empty() && sound_secs < SHORTEST_ECHO;
        let astray =
            short && !cough && (echo || went_astray(&segments, speech_secs, selected_language));
        let sparse = short
            && !self.dictation
            && speech_secs > LOST_SENTENCE
            && (count_letters(&segments) as f32) < speech_secs * SLOW_JAPANESE;
        let transcript = Transcript {
            language: Some(selected_language.to_string()),
            segments,
        };
        let speech_ms = match &time_map {
            Some(map) => {
                let spans = map.iter();
                spans
                    .map(|span| (span.orig_start_ms, span.orig_start_ms + span.dur_ms))
                    .collect()
            }
            None => Vec::new(),
        };
        Ok(Decoded {
            transcript,
            punctuated,
            astray,
            sparse,
            speech_ms,
            talk_ms,
        })
    }
}

/// Map a filtered PCM span to its original timeline.
struct TimeSpan {
    /// Filtered start in ms
    filtered_start_ms: u64,
    /// Original start in ms
    orig_start_ms: u64,
    /// Duration in ms
    dur_ms: u64,
}

const VAD_PAD_MS: u64 = 200;

/// Seconds of speech from which an echo stands for words that were not written. Of 40 clips with one
/// second of speech none came back as an echo, of 40 with two seconds 3 did.
const SHORTEST_ECHO: f32 = 1.0;

/// Seconds of speech in two audio windows. In a longer recording the other windows show how much text to
/// expect, so that a lost part is found (ADR-0068).
const SHORT_RECORDING: f32 = 60.0;

/// Letters for a second of Japanese speech below which a sentence can be missing from a short recording. Of 135
/// recordings with one to three sentences, 17 are read more slowly. With one sentence left out, 128 of
/// 129 are below it (ADR-0069).
const SLOW_JAPANESE: f32 = 4.5;

/// Seconds of speech without text from which a sentence must be missing (Issue #448).
const LOST_SENTENCE: f32 = 5.0;

/// Re-detect language across a pause of at least 750 ms before VAD padding.
const MIXED_LANGUAGE_PAUSE_MS: u64 = 750;

fn mixed_language_windows(ranges: &[(usize, usize)], total: usize) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return Vec::new();
    }
    let retained_gap = (MIXED_LANGUAGE_PAUSE_MS - 2 * VAD_PAD_MS) as usize * 16;
    let mut windows = Vec::new();
    let mut start = 0;
    for pair in ranges.windows(2) {
        if pair[1].0.saturating_sub(pair[0].1) >= retained_gap {
            let cut = pair[0].1 + (pair[1].0 - pair[0].1) / 2;
            windows.push((start, cut));
            start = cut;
        }
    }
    windows.push((start, total));
    windows
}

/// Windows with one language each (ADR-0061). Each cut moves back to the last pause of the 10 s
/// before the switch, but never before the previous switch: to the middle of the part of the pause
/// in there. Inside a pause, without one in reach or without VAD ranges it stays at the switch.
/// Empty windows are left out and neighbours with the same language become one.
fn switch_language_windows<'a>(
    ranges: &[(usize, usize)],
    total: usize,
    switches: &'a [LanguageSwitch],
) -> Vec<(usize, usize, Option<&'a str>)> {
    // The pauses are the gaps around and between the (disjoint, ascending) speech ranges. Between
    // two ranges a gap is left only after 0.4 s of silence, because both have padding. The first
    // and the last gap have padding on one side, so the same silence leaves more than one padding.
    let pad = (VAD_PAD_MS * 16) as usize;
    let speech_ends = [0].into_iter().chain(ranges.iter().map(|r| r.1));
    let speech_starts = ranges.iter().map(|r| r.0).chain([total]);
    let pauses: Vec<_> = speech_ends
        .zip(speech_starts)
        .filter(|&(start, end)| {
            let at_an_edge = start == 0 || end == total;
            end.saturating_sub(start) > if at_an_edge { pad } else { 0 }
        })
        .collect();
    let mut windows: Vec<(usize, usize, Option<&str>)> = Vec::new();
    let mut prev_at = 0;
    for (i, switch) in switches.iter().enumerate() {
        let at = usize::try_from(switch.at_ms.saturating_mul(16)).unwrap_or(usize::MAX);
        // So the cuts never cross and no language between two switches disappears.
        let earliest = prev_at.max(at.saturating_sub(10 * 16_000));
        let cut = match pauses.iter().rev().find(|p| p.0 <= at) {
            _ if i == 0 => 0,
            _ if at >= total => total,
            Some(&(_, end)) if at <= end => at,
            Some(&(start, end)) if end > earliest => (start.max(earliest) + end) / 2,
            _ => at,
        };
        prev_at = at;
        let language = Some(switch.language.as_str());
        let start = windows.last_mut().map_or(0, |last| {
            last.1 = cut.max(last.0);
            last.1
        });
        windows.push((start, total, language));
    }
    // Leave out the empty windows, then join neighbours with the same language.
    windows.retain(|w| w.0 < w.1);
    windows.dedup_by(|next, prev| {
        let same = prev.2 == next.2;
        if same {
            prev.1 = next.1;
        }
        same
    });
    windows
}

/// The language whose windows cover the most audio.
fn dominant_language(windows: &[(usize, usize, Option<&str>)]) -> Option<String> {
    let covered =
        |l: Option<&str>| -> usize { windows.iter().filter(|w| w.2 == l).map(|w| w.1 - w.0).sum() };
    // max_by_key keeps the last maximum; reversed, a tie goes to the earlier language.
    let language = windows.iter().rev().max_by_key(|w| covered(w.2));
    language.and_then(|w| w.2).map(str::to_string)
}

fn window_progress(start: usize, end: usize, total: usize, pct: i32) -> i32 {
    if total == 0 {
        return 100;
    }
    ((start as u128 * 100 + (end - start) as u128 * pct.clamp(0, 100) as u128) / total as u128)
        as i32
}

/// Pad VAD spans on both sides and compute sample ranges.
fn padded_sample_ranges(segs_ms: &[(u64, u64)], total: usize) -> Vec<(usize, usize)> {
    let ms_to_sample = |ms: u64| ((ms as f32 / 1000.0) * SAMPLE_RATE_F) as usize;
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut prev_end = 0usize;
    for &(o0_ms, o1_ms) in segs_ms {
        let i0 = ms_to_sample(o0_ms.saturating_sub(VAD_PAD_MS)).max(prev_end);
        let i1 = ms_to_sample(o1_ms + VAD_PAD_MS).min(total);
        if i0 >= i1 {
            continue;
        }
        out.push((i0, i1));
        prev_end = i1;
    }
    out
}

/// The speech in a recording of `total_ms` without the padding of its spans. A side where
/// the padding touches another span or an end of the recording counts as speech, because it may be cut.
fn without_padding(map: &[TimeSpan], total_ms: u64) -> TalkTimes {
    let end = |span: &TimeSpan| span.orig_start_ms + span.dur_ms;
    // The times are rounded down.
    let padding = |left: u64, right: u64| if right > left + 2 { VAD_PAD_MS } else { 0 };
    map.iter()
        .enumerate()
        .map(|(i, span)| {
            let before = i.checked_sub(1).map_or(0, |last| end(&map[last]));
            let after = map.get(i + 1).map_or(total_ms, |next| next.orig_start_ms);
            let start = span.orig_start_ms + padding(before, span.orig_start_ms);
            (start, end(span).saturating_sub(padding(end(span), after)))
        })
        .filter(|(start, end)| start < end)
        .collect()
}

/// Give very quiet speech a usable level for Silero without changing Whisper's audio.
/// Use the 90th percentile of nonzero one-second block RMS values: digital silence
/// must not hide a short utterance, and an isolated loud sound must not prevent gain
/// on an otherwise quiet track. Normal-level audio is borrowed without a PCM copy.
/// The gain is capped at 16x (24 dB); VAD still decides whether speech is present.
pub fn vad_analysis_pcm(pcm: &[f32]) -> Cow<'_, [f32]> {
    let mut levels: Vec<f32> = pcm
        .chunks(SAMPLE_RATE_F as usize)
        .map(|block| (block.iter().map(|s| s * s).sum::<f32>() / block.len() as f32).sqrt())
        .filter(|rms| *rms > 0.0)
        .collect();
    if levels.is_empty() {
        return Cow::Borrowed(pcm);
    }
    levels.sort_unstable_by(f32::total_cmp);
    let reference = levels[(levels.len() - 1) * 9 / 10];
    if !reference.is_finite() || reference >= 0.01 {
        return Cow::Borrowed(pcm);
    }
    let gain = (0.05 / reference).min(16.0);
    Cow::Owned(pcm.iter().map(|s| (s * gain).clamp(-1.0, 1.0)).collect())
}

/// Extract speech with Silero and keep a map to original time.
fn vad_filter(model_path: &str, pcm: &[f32]) -> Result<(Vec<f32>, Vec<TimeSpan>)> {
    let ranges = vad_sample_ranges(model_path, pcm)?;
    Ok(concat_ranges(pcm, &ranges))
}

/// [`vad_sample_ranges`] for callers that do not run Whisper themselves.
fn speech_ranges(model_path: &Path, pcm: &[f32]) -> Result<Vec<(usize, usize)>> {
    crate::ffi_guard::guard("発話区間の検出 (silero)", || {
        vad_sample_ranges(&model_path.to_string_lossy(), pcm)
    })?
}

/// Settings for a Silero context: one thread instead of whisper.cpp's four.
///
/// The model is tiny and runs about 30 times per second of audio, so sharing each run between
/// threads costs more than it saves. ggml's threads also spin while they wait for each other. With
/// four of them on a Mac with three cores, 46 s of audio took over four minutes instead of a
/// fraction of a second. The spans are the same with any number of threads.
pub fn vad_context_params() -> WhisperVadContextParams {
    let mut params = WhisperVadContextParams::new();
    params.set_n_threads(1);
    params
}

/// Detect and pad original-time speech ranges with the same policy for both modes.
fn vad_sample_ranges(model_path: &str, pcm: &[f32]) -> Result<Vec<(usize, usize)>> {
    let mut vctx = WhisperVadContext::new(model_path, vad_context_params())
        .map_err(|e| CoreError::Model(format!("vad ctx: {e:?}")))?;
    let segs = {
        // Release the analysis copy before allocating the filtered Whisper input.
        // Spans refer to the same sample indices; concat_ranges below reads the original PCM.
        let analysis = vad_analysis_pcm(pcm);
        vctx.segments_from_samples(WhisperVadParams::new(), &analysis)
            .map_err(|e| CoreError::Model(format!("vad segments: {e:?}")))?
    };

    // Convert centiseconds to milliseconds.
    let segs_ms: Vec<(u64, u64)> = segs
        .into_iter()
        .map(|seg| {
            (
                (seg.start.max(0.0) * 10.0) as u64,
                (seg.end.max(0.0) * 10.0) as u64,
            )
        })
        .collect();

    Ok(padded_sample_ranges(&segs_ms, pcm.len()))
}

/// Silence inserted between two speech ranges that were not adjacent in the original audio.
///
/// Gluing the ranges back to back hands whisper one continuous stream with no pauses, and it
/// then merges many short utterances into one long segment and drops the short replies
/// in between, such as yes or OK. A one-second pause restores utterance boundaries:
/// on a 257 s two-track meeting the segment count went from 26 to 39 (mic) and 35 to 71
/// (system) with the same content and ~20% more whisper wall time (ADR-0031).
const VAD_GAP_MS: u64 = 1000;

/// Concatenate the sample ranges into the PCM whisper will see, with [`VAD_GAP_MS`] of silence
/// between ranges that are not adjacent in the original, and build the filtered→original map.
/// Gap regions are not covered by the map; [`filtered_ms_to_original`] snaps times inside a gap
/// to the neighbouring range.
fn concat_ranges(pcm: &[f32], ranges: &[(usize, usize)]) -> (Vec<f32>, Vec<TimeSpan>) {
    let sample_to_ms = |s: usize| ((s as f32 / SAMPLE_RATE_F) * 1000.0) as u64;
    let gap_samples = ((VAD_GAP_MS as f32 / 1000.0) * SAMPLE_RATE_F) as usize;
    // Filtered audio includes gaps. The map tracks each speech span.
    let total: usize = ranges.iter().map(|&(i0, i1)| i1 - i0).sum();
    let mut filtered: Vec<f32> =
        Vec::with_capacity(total + gap_samples * ranges.len().saturating_sub(1));
    let mut map: Vec<TimeSpan> = Vec::with_capacity(ranges.len());
    let mut prev_end: Option<usize> = None;
    for &(i0, i1) in ranges {
        if matches!(prev_end, Some(pe) if i0 > pe) {
            filtered.resize(filtered.len() + gap_samples, 0.0);
        }
        map.push(TimeSpan {
            filtered_start_ms: sample_to_ms(filtered.len()),
            orig_start_ms: sample_to_ms(i0),
            dur_ms: sample_to_ms(i1 - i0),
        });
        filtered.extend_from_slice(&pcm[i0..i1]);
        prev_end = Some(i1);
    }
    (filtered, map)
}

fn pcm_secs(pcm: &[f32]) -> f32 {
    pcm.len() as f32 / SAMPLE_RATE_F
}

/// A pause between two sentences, or the breath before the next one.
const LONG_PAUSE_MS: u64 = 700;
/// Somebody who speaks this long without one is cut in a shorter pause, or the whole text would still
/// be to do at the end.
const NO_LONG_PAUSE_MS: u64 = 60_000;
/// The voice detection finds no shorter pause.
const SHORTEST_PAUSE_MS: u64 = 100;

/// Where a recording that still goes on can be cut, as a sample index: in its last long pause, if
/// that comes after `min` samples. The part before it can be transcribed while the user speaks. If
/// nobody has spoken at all, that is nearly the end. After a minute without a long pause it is the
/// longest one, and without any pause the quietest moment.
pub fn last_pause(vad_model: &Path, pcm: &[f32], min: usize) -> Result<Option<usize>> {
    let speech = crate::ffi_guard::guard("音声検出 (silero)", || {
        vad_sample_ranges(&vad_model.to_string_lossy(), pcm)
    })??;
    Ok(cut_in_last_pause(&speech, pcm.len(), min).or_else(|| quietest_moment(pcm, min)))
}

/// Music or a television in the background can look like speech without a pause.
fn quietest_moment(pcm: &[f32], min: usize) -> Option<usize> {
    if pcm.len() < NO_LONG_PAUSE_MS as usize * 16 {
        return None;
    }
    let block = SHORTEST_PAUSE_MS as usize * 16;
    let loudness = |block: &[f32]| block.iter().map(|sample| sample * sample).sum::<f32>();
    pcm.chunks_exact(block)
        .enumerate()
        .skip(min.div_ceil(block))
        .min_by(|(_, a), (_, b)| loudness(a).total_cmp(&loudness(b)))
        .map(|(number, _)| number * block + block / 2)
}

fn cut_in_last_pause(speech: &[(usize, usize)], total: usize, min: usize) -> Option<usize> {
    let samples = |ms: u64| ms as usize * 16;
    if speech.is_empty() {
        return total
            .checked_sub(samples(LONG_PAUSE_MS / 2))
            .filter(|cut| *cut >= min);
    }
    let next_starts = speech
        .iter()
        .skip(1)
        .map(|next| next.0 + samples(VAD_PAD_MS));
    let pauses = speech
        .iter()
        .zip(next_starts.chain([total]))
        .map(|(range, next)| (range.1.saturating_sub(samples(VAD_PAD_MS)), next));
    let last_long = pauses
        .clone()
        .filter(|(end, next)| next.saturating_sub(*end) >= samples(LONG_PAUSE_MS))
        .map(|(end, next)| (end + next) / 2)
        .filter(|cut| *cut >= min)
        .last();
    if last_long.is_some() || total < samples(NO_LONG_PAUSE_MS) {
        return last_long;
    }
    // The padding hides how short a short pause is, so the cut is close to its start. The user may
    // still speak at the end.
    pauses
        .take(speech.len() - 1)
        .filter(|(end, _)| *end >= min)
        .max_by_key(|(end, next)| next.saturating_sub(*end))
        .map(|(end, _)| end + samples(SHORTEST_PAUSE_MS / 2))
}

/// Convert filtered milliseconds back to original time.
///
/// Both timelines are sorted.
fn filtered_ms_to_original(map: &[TimeSpan], t_ms: u64, at_end: bool) -> u64 {
    let Some(first) = map.first() else {
        return t_ms;
    };
    let mut chosen = first;
    let mut next: Option<&TimeSpan> = None;
    for span in map {
        // At boundaries, keep ends in the previous span and starts in the next.
        let past = if at_end {
            t_ms > span.filtered_start_ms
        } else {
            t_ms >= span.filtered_start_ms
        };
        if past {
            chosen = span;
        } else {
            next = Some(span);
            break;
        }
    }
    // A start that falls inside an inserted silence gap belongs to the next span. The gap's first
    // sample (== the previous span's end) counts as inside: whisper and the VAD both work in
    // 10 ms units, so an exact hit is realistic, and a start left at the previous span's end
    // would place the subtitle before the removed silence.
    if !at_end && t_ms >= chosen.filtered_start_ms + chosen.dur_ms {
        if let Some(n) = next {
            return n.orig_start_ms;
        }
    }
    // Clamp offsets to the span length for gaps and overruns.
    let offset = (t_ms - chosen.filtered_start_ms).min(chosen.dur_ms);
    chosen.orig_start_ms + offset
}

/// Map one whisper segment's `[start, end]` (filtered ms) to original time, keeping
/// `start <= end`. A segment that lies entirely inside an inserted silence gap would otherwise
/// get its start snapped forward and its end snapped backward, and the inverted interval would
/// reach the database and the SRT export. Such a segment is re-anchored at the next span's
/// start and keeps whisper's own duration, clamped to that span, so it still has a nonzero
/// interval for SRT cues and for speaker assignment by overlap (a zero-length whisper segment
/// stays zero-length, as it does without a gap).
fn remap_segment(map: &[TimeSpan], start_ms: u64, end_ms: u64) -> (u64, u64) {
    let s = filtered_ms_to_original(map, start_ms, false);
    let e = filtered_ms_to_original(map, end_ms, true);
    if e >= s {
        return (s, e);
    }
    let dur = end_ms.saturating_sub(start_ms);
    match map.iter().find(|sp| sp.filtered_start_ms > start_ms) {
        Some(next) => (
            next.orig_start_ms,
            next.orig_start_ms + dur.min(next.dur_ms),
        ),
        None => (s, s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_windows_split_at_long_pauses_without_cutting_speech() {
        let ranges = [(800, 2400), (4000, 8000), (24000, 32000)];
        let windows = mixed_language_windows(&ranges, 40000);
        assert_eq!(windows, [(0, 16000), (16000, 40000)]);
        for (start, end) in ranges {
            assert_eq!(
                windows
                    .iter()
                    .filter(|(a, b)| *a <= start && end <= *b)
                    .count(),
                1
            );
        }
        assert_eq!(windows.iter().map(|(a, b)| b - a).sum::<usize>(), 40000);
    }

    #[test]
    fn mixed_windows_handle_silence_and_the_padded_gap_threshold() {
        assert!(mixed_language_windows(&[], 48000).is_empty());
        assert_eq!(
            mixed_language_windows(&[(0, 16000), (21599, 32000)], 32000),
            [(0, 32000)]
        );
        assert_eq!(
            mixed_language_windows(&[(0, 16000), (21600, 32000)], 32000),
            [(0, 18800), (18800, 32000)]
        );
    }

    /// Windows in ms for 40 s of audio with the given speech ranges (samples).
    fn switch_windows(speech: &[(usize, usize)], list: &[(u64, &str)]) -> String {
        let list = list.iter().map(|&(at_ms, l)| (at_ms, l.to_string()));
        let list: Vec<_> = list
            .map(|(at_ms, language)| LanguageSwitch { at_ms, language })
            .collect();
        let windows = switch_language_windows(speech, 40 * 16_000, &list);
        let text: Vec<_> = windows
            .iter()
            .map(|w| format!("{}-{} {}", w.0 / 16, w.1 / 16, w.2.unwrap()))
            .collect();
        text.join(", ")
    }

    #[test]
    fn switch_windows_cut_in_the_last_pause_within_ten_seconds() {
        // The pause 20-22 s lies 8 s before a switch at 30 s and 15 s before one at 36 s.
        let speech = [(0, 20 * 16_000), (22 * 16_000, 40 * 16_000)];
        assert_eq!(switch_windows(&speech, &[(0, "ja")]), "0-40000 ja");
        let at_30 = switch_windows(&speech, &[(0, "ja"), (30_000, "en")]);
        assert_eq!(at_30, "0-21000 ja, 21000-40000 en");
        let at_36 = switch_windows(&speech, &[(0, "ja"), (36_000, "en")]);
        assert_eq!(at_36, "0-36000 ja, 36000-40000 en");
        let in_pause = switch_windows(&speech, &[(0, "ja"), (21_500, "en")]);
        assert_eq!(in_pause, "0-21500 ja, 21500-40000 en");
        // Only the first of two switches after the same pause may use it.
        let back = switch_windows(&speech, &[(0, "ja"), (22_500, "en"), (31_000, "ja")]);
        assert_eq!(back, "0-21000 ja, 21000-31000 en, 31000-40000 ja");
        let around = switch_windows(&speech, &[(0, "ja"), (21_500, "en"), (23_000, "ja")]);
        assert_eq!(around, "0-21500 ja, 21500-21750 en, 21750-40000 ja");
        // Of a long pause only the part in the 10 s before the switch counts.
        let long = switch_windows(&[(30 * 16_000, 40 * 16_000)], &[(0, "ja"), (32_000, "en")]);
        assert_eq!(long, "0-26000 ja, 26000-40000 en");
        // Silence at the start counts as a pause after 0.4 s too (0.2 s of it is padding).
        let starts_at = |ms: usize| {
            let speech = [(ms * 16 - 200 * 16, 40 * 16_000)];
            switch_windows(&speech, &[(0, "ja"), (6_000, "en")])
        };
        assert_eq!(starts_at(300), "0-6000 ja, 6000-40000 en");
        assert_eq!(starts_at(400), "0-6000 ja, 6000-40000 en");
        assert_eq!(starts_at(500), "0-150 ja, 150-40000 en");
        // After the end of the audio nothing changes, even with a pause in reach.
        assert_eq!(
            switch_windows(&speech, &[(0, "ja"), (45_000, "en")]),
            "0-40000 ja"
        );
    }

    #[test]
    fn switch_windows_without_speech_cut_at_the_switches() {
        let list = [(0, "en"), (10_000, "ja"), (35_000, "en")];
        let expected = "0-10000 en, 10000-35000 ja, 35000-40000 en";
        assert_eq!(switch_windows(&[], &list), expected);
        let windows = [
            (0, 10, Some("en")),
            (10, 35, Some("ja")),
            (35, 40, Some("en")),
        ];
        assert_eq!(dominant_language(&windows).as_deref(), Some("ja"));
    }

    #[test]
    fn mixed_progress_does_not_restart_at_window_boundaries() {
        let progress: Vec<_> = [(0, 100), (100, 400)]
            .into_iter()
            .flat_map(|(start, end)| [0, 50, 100].map(|pct| window_progress(start, end, 400, pct)))
            .collect();
        assert_eq!(progress, [0, 12, 25, 25, 62, 100]);
        assert_eq!(window_progress(100, 400, 400, -1), 25);
        assert_eq!(window_progress(100, 400, 400, 101), 100);
        assert_eq!(window_progress(0, 0, 0, 0), 100);
    }

    #[test]
    fn vad_analysis_recovers_quiet_level_despite_an_isolated_loud_sound() {
        let mut pcm = vec![0.002; 16_000 * 20];
        pcm[16_000 * 10..16_000 * 11].fill(1.0);
        let analysis = vad_analysis_pcm(&pcm);
        assert_eq!(analysis.len(), pcm.len());
        assert!(
            analysis[0] >= 0.03,
            "quiet speech needs useful VAD input level"
        );
        assert!(analysis.iter().all(|s| s.abs() <= 1.0));
        assert_eq!(pcm[0], 0.002, "Whisper must retain the original samples");
        assert_eq!(pcm[16_000 * 10], 1.0);
    }

    #[test]
    fn vad_analysis_leaves_normal_audio_and_silence_borrowed() {
        for pcm in [vec![], vec![0.0; 16_000], vec![0.05; 16_000]] {
            assert!(matches!(vad_analysis_pcm(&pcm), Cow::Borrowed(_)));
        }
    }

    #[test]
    fn vad_analysis_bounds_gain_and_handles_partial_blocks() {
        let pcm = vec![0.0001; 731];
        let analysis = vad_analysis_pcm(&pcm);
        assert_eq!(analysis.len(), pcm.len());
        assert!(analysis[0] > pcm[0]);
        assert!(
            analysis[0] <= pcm[0] * 16.0,
            "never amplify arbitrarily quiet noise without a bound"
        );
    }

    #[test]
    fn vad_analysis_silence_padding_does_not_hide_quiet_speech() {
        let mut pcm = vec![0.0; 16_000 * 20];
        pcm[..16_000].fill(0.002);
        let analysis = vad_analysis_pcm(&pcm);
        assert!(analysis[0] >= 0.03);
        assert!(analysis[16_000..].iter().all(|&s| s == 0.0));
    }

    /// Opt-in real-model check. The fixture is public FLEURS speech, never a meeting recording.
    /// See ADR-0035 for the pinned fixture and environment variables.
    #[test]
    #[ignore = "requires the pinned public WAV, local Whisper/VAD models, and GPU access"]
    fn vad_keeps_attenuated_public_speech_and_rejects_silence() {
        use sha2::{Digest, Sha256};
        let audio = std::env::var("MOJIROKU_TEST_SPEECH_WAV").expect("MOJIROKU_TEST_SPEECH_WAV");
        let models =
            PathBuf::from(std::env::var("MOJIROKU_TEST_MODELS").expect("MOJIROKU_TEST_MODELS"));
        let bytes = std::fs::read(&audio).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            "697876fbd65b56e578f94a0eed8fa23ef2f0afbb149c83f402135448abed344e",
            "use the pinned public fixture"
        );
        let mut pcm = crate::audio::decode_to_pcm16k_mono(audio).unwrap();
        let rms = (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len() as f32).sqrt();
        for sample in &mut pcm {
            *sample *= 0.0003 / rms;
        }
        let mut engine =
            WhisperStt::load(models.join(crate::models::DEFAULT_WHISPER_MODEL), None).unwrap();
        let raw = engine.transcribe(&pcm, None).unwrap();
        assert!(engine.transcribe(&pcm, Some(MIXED_LANGUAGE_MODE)).is_err());
        let words = |t: &Transcript| {
            t.segments
                .iter()
                .flat_map(|s| s.text.split_whitespace())
                .map(|word| {
                    word.trim_matches(|c: char| !c.is_alphanumeric())
                        .to_lowercase()
                })
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert!(
            words(&raw).split_whitespace().count() >= 10,
            "the decoder can hear this fixture"
        );
        engine = engine.with_required_vad();
        engine.vad_model_path = Some(models.join(crate::models::DEFAULT_VAD_MODEL));
        let filtered = engine.transcribe(&pcm, None).unwrap();
        let mixed = engine.transcribe(&pcm, Some(MIXED_LANGUAGE_MODE)).unwrap();
        assert_eq!(words(&mixed), words(&filtered));
        assert_eq!(
            words(&filtered),
            words(&raw),
            "VAD must not discard the audible sentence"
        );
        assert!(filtered
            .segments
            .iter()
            .all(|s| s.start_ms <= s.end_ms && s.end_ms <= 12_440));
        assert!(engine
            .transcribe(&vec![0.0; 16_000 * 60], None)
            .unwrap()
            .segments
            .is_empty());
        assert!(engine
            .transcribe(&vec![0.0; 16_000 * 60], Some(MIXED_LANGUAGE_MODE))
            .unwrap()
            .segments
            .is_empty());

        let mut noise_state = 17_u64;
        let noise: Vec<f32> = (0..16_000 * 20)
            .map(|_| {
                noise_state = noise_state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1);
                (noise_state >> 32) as i32 as f32 / i32::MAX as f32 * 0.0003
            })
            .collect();
        for mode in [None, Some(MIXED_LANGUAGE_MODE)] {
            assert!(engine.transcribe(&noise, mode).unwrap().segments.is_empty());
        }

        use std::io::Write;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let broken_vad = std::env::temp_dir().join(format!(
            "mojiroku-broken-vad-{}-{stamp}.bin",
            std::process::id()
        ));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&broken_vad)
            .unwrap()
            .write_all(b"invalid VAD model")
            .unwrap();
        engine.vad_model_path = Some(broken_vad.clone());
        let corrupt = engine.transcribe(&pcm, None);
        let mixed_corrupt = engine.transcribe(&pcm, Some(MIXED_LANGUAGE_MODE));
        std::fs::remove_file(&broken_vad).unwrap();
        assert!(
            corrupt.is_err(),
            "required VAD must not fall back to raw PCM"
        );
        assert!(mixed_corrupt.is_err(), "mixed mode requires successful VAD");
        assert!(
            engine.transcribe(&pcm, None).is_err(),
            "removed VAD must fail closed"
        );
        assert!(engine.transcribe(&pcm, Some(MIXED_LANGUAGE_MODE)).is_err());
        engine.vad_model_path = None;
        assert!(
            engine.transcribe(&pcm, None).is_err(),
            "missing VAD must fail closed"
        );
    }

    #[test]
    fn decoder_disables_rolling_text_history() {
        // no_context alone only clears history at the start of full(), not between its
        // audio windows. Pin the separate history budget against dependency defaults.
        for language in ["ja", "en"] {
            for decoding in [DecodingStrategy::Greedy, DecodingStrategy::BeamSearch5] {
                let mut params = FullParams::new(decoding.sampling());
                configure_decoder(&mut params, language, &[]);
                let debug = format!("{params:?}");
                assert!(debug.contains("n_max_text_ctx: 0,"), "{debug}");
            }
        }
    }

    #[test]
    fn decoder_carries_terms_without_decoded_text() {
        let tokens = [10, 20, 30];
        for language in ["ja", "en"] {
            for decoding in [DecodingStrategy::Greedy, DecodingStrategy::BeamSearch5] {
                let mut params = FullParams::new(decoding.sampling());
                configure_decoder(&mut params, language, &tokens);
                let debug = format!("{params:?}");
                assert!(debug.contains("carry_initial_prompt: true,"), "{debug}");
                assert!(debug.contains("prompt_n_tokens: 3,"), "{debug}");
                // Budget left for decoded text: 4 - 3 terms - 1 marker = 0.
                assert!(debug.contains("n_max_text_ctx: 4,"), "{debug}");
            }
        }
    }

    #[test]
    fn terms_are_joined_whole_until_the_token_budget() {
        let chars = |text: &str| Ok(text.chars().collect::<Vec<_>>());
        let terms = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        let pick = |list: &[String], language| {
            let (used, tokens) =
                select_term_tokens(list, language, MAX_TERM_TOKENS, chars).unwrap();
            (used, tokens.into_iter().collect::<String>())
        };

        let joined = |used, text: &str| (used, text.to_string());
        assert_eq!(
            pick(&terms(&["文字録", "ずんだ"]), "ja"),
            joined(2, "文字録、ずんだ")
        );
        assert_eq!(
            pick(&terms(&["Mojiroku", "Tauri"]), "en"),
            joined(2, "Mojiroku, Tauri")
        );
        // A pasted tab or line break stays a word boundary. Blank entries are not terms, so
        // the log line does not count them.
        assert_eq!(
            clean_terms(&terms(&["Taro\tYamada\n", " \0", " New \r\n York", ""])),
            ["Taro Yamada", "New York"]
        );
        assert_eq!(clean_terms(&terms(&["　山田　太郎 "])), ["山田　太郎"]);

        // 100 + 2 + 100 = 202 tokens fit. The third term would make 234, so it is left out
        // whole, and "w" is still used.
        let long = terms(&[&"x".repeat(100), &"y".repeat(100), &"z".repeat(30), "w"]);
        assert_eq!(
            pick(&long, "en"),
            (3, format!("{}, {}, w", "x".repeat(100), "y".repeat(100)))
        );
        assert_eq!(pick(&terms(&[&"x".repeat(223)]), "en").1.len(), 223);
        assert_eq!(
            pick(&terms(&[&"x".repeat(224), "ok"]), "en"),
            joined(1, "ok")
        );
        assert_eq!(pick(&[], "ja"), joined(0, ""));

        // The slow tokenizer sees neither a pasted text nor a term after the budget is full.
        let mut calls = 0;
        let list = terms(&[&"x".repeat(224), &"y".repeat(223), "z"]);
        let result = select_term_tokens(&list, "en", MAX_TERM_TOKENS, |text| {
            calls += 1;
            chars(text)
        });
        assert_eq!(result.unwrap().0, 1);
        assert_eq!(calls, 1);
    }

    #[test]
    fn a_transcript_that_cannot_be_right_is_noticed() {
        let astray = |text: &str, secs: f32, language: &str| {
            let segment = Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 0,
                text: text.into(),
                speaker_id: None,
            };
            went_astray(&[segment], secs, language)
        };
        assert!(astray("次の文章は、字幕を作成します。", 15.2, "ja"));
        assert!(astray(
            "皮を簡単に手に入れやすいヤギを飼い始めました。皮を簡単に手に入れやすいヤギを飼い始めました。",
            5.7,
            "ja"
        ));
        assert!(astray(
            "In about 400 AD, about 400 AD, about 400 AD",
            2.2,
            "en"
        ));
        assert!(!astray(
            "通常、ここではいつも観光客や業者たちが発する音が聞こえてきます。",
            4.1,
            "ja"
        ));
        assert!(!astray("はい。", 1.5, "ja"));
        assert!(!astray("はい、はい、はい。", 2.0, "ja"));
        assert!(!astray(
            "ありがとうございます。ありがとうございます。",
            3.0,
            "ja"
        ));
        assert!(!astray("So it feared nothing except", 2.0, "en"));
        // A cough. Without the text before the audio, Whisper would write "Thank you." for it.
        assert!(!astray("", 1.0, "en"));
    }

    #[test]
    fn a_reply_in_a_live_caption_gets_the_whole_window() {
        let window = |secs: f32, speech_secs: f32, live_captions: bool| {
            short_window((secs * SAMPLE_RATE_F) as usize, speech_secs, live_captions)
        };
        for live_captions in [true, false] {
            assert_eq!(window(4.0, 4.0, live_captions), Some(512));
            assert_eq!(window(8.0, 7.0, live_captions), Some(512));
            assert_eq!(window(8.1, 7.1, live_captions), None);
        }
        assert_eq!(window(1.0, 1.0, true), None);
        // Three replies with a pause after each.
        assert_eq!(window(4.7, 2.7, true), None);
        // Somebody waits for a dictation.
        assert_eq!(window(1.0, 1.0, false), Some(512));
    }

    #[test]
    fn text_that_whisper_does_not_believe_is_noticed() {
        assert!(is_unsure(&[-0.4, -3.1, -7.0]));
        // One rare word, such as a name, is not enough.
        assert!(!is_unsure(&[-0.1, -0.2, -2.6, -0.1]));
        assert!(!is_unsure(&[]));
    }

    #[test]
    fn a_second_try_wins_only_with_a_sentence_more() {
        let transcript = |text: &str| Transcript {
            language: Some("ja".into()),
            segments: vec![Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 0,
                text: text.into(),
                speaker_id: None,
            }],
        };
        let one = transcript("一方、多くの国では、交通は一年中続いています。");
        let same = transcript("一方多くの国では交通は1年中ほぼ続いています");
        let two =
            transcript("厳しい目が向けられていました一方多くの国では交通は一年中続いています");
        assert!(has_a_sentence_more(&two, &one));
        assert!(!has_a_sentence_more(&same, &one));
        assert!(!has_a_sentence_more(&one, &two));
    }

    #[test]
    fn a_segment_with_much_speech_and_little_text_lost_a_sentence() {
        let segment = |start_ms, end_ms, letters| Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: "あ".repeat(letters) + "。",
            speaker_id: None,
        };
        // Four letters a second on average, and in the third segment less than two.
        let segments = [
            segment(0, 10_000, 45),
            segment(10_000, 16_000, 30),
            segment(16_000, 30_000, 25),
            segment(30_000, 50_000, 100),
        ];
        let lost = |speech_ms: &[(u64, u64)]| lost_letters(&segments, speech_ms);
        assert_eq!(lost(&[(0, 50_000)]), [None, None, Some(31), None]);
        // Nobody talks in the rest of the third segment.
        let speech_ms = [(0, 21_500), (29_500, 50_000)];
        assert_eq!(lost(&speech_ms), [None; 4]);
        // Without the voice detection a pause could pass for speech.
        assert_eq!(lost(&[]), [None; 4]);
        // A segment alone has no other one to compare it with.
        assert_eq!(lost_letters(&segments[2..3], &[(0, 50_000)]), [None]);
        assert_eq!(lost_letters(&[], &[]), []);
    }

    #[test]
    fn a_second_transcript_must_be_better_than_the_first() {
        let segment = |text: &str| Segment {
            idx: 0,
            start_ms: 0,
            end_ms: 5_000,
            text: text.into(),
            speaker_id: None,
        };
        let better = |old: &str, missing: usize, new: &str| {
            let new: Vec<_> = (!new.is_empty())
                .then(|| segment(new))
                .into_iter()
                .collect();
            is_better(&segment(old), missing, &new)
        };
        let whole = "昨日の会議で予定を決めました。来週の月曜日に始めます。";
        assert!(better("来週の月曜日に始めます。", 14, whole));
        assert!(!better(
            "来週の月曜日に始めます。",
            14,
            "来週の月曜日から始めます。"
        ));
        // Made up, and written twice. What was really said can be shorter, but not much.
        let twice = "日本語の文章は、日本語の文章を作成しています。".repeat(2);
        assert!(better(&twice, 0, "数学か何かで、残りの4日が日本史。"));
        assert!(!better(&twice, 0, ""));
        assert!(!better(&twice, 0, "はい。"));
        // Somebody did say it twice.
        assert!(!better(&twice, 0, &twice));
        // However often it was written.
        let often = twice.repeat(4);
        assert!(better(&often, 0, "数学か何かで、残りの4日が日本史。"));
        assert!(!better(&often, 0, "はい。"));
    }

    #[test]
    fn speech_between_two_segments_is_a_lost_sentence_too() {
        let segment = |start_ms, end_ms| Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: "これは文です".into(),
            speaker_id: None,
        };
        let parts = with_gaps(vec![segment(500, 2_000), segment(9_000, 10_500)], 20_000);
        let times: Vec<_> = parts.iter().map(|p| (p.start_ms, p.end_ms)).collect();
        assert_eq!(
            times,
            [
                (0, 500),
                (500, 2_000),
                (2_000, 9_000),
                (9_000, 10_500),
                (10_500, 20_000)
            ]
        );
        // After the last segment there is only silence.
        let lost = lost_letters(&parts, &[(500, 10_500)]);
        assert_eq!(lost, [None, None, Some(28), None, None]);
        // Without any text nothing tells speech from noise.
        let nothing = with_gaps(Vec::new(), 20_000);
        assert_eq!(lost_letters(&nothing, &[(0, 20_000)]), [None]);
    }

    #[test]
    fn the_text_before_the_audio_ends_with_a_full_stop() {
        assert_eq!(
            after_terms("ja", true, true),
            "。次の文章には、句読点を付けます。"
        );
        assert_eq!(
            after_terms("ja", false, true),
            "次の文章には、句読点を付けます。"
        );
        assert_eq!(after_terms("en", true, false), ".");
        assert_eq!(after_terms("en", false, false), "");
        let dictation = after_terms("en", true, true);
        assert_eq!(dictation, ". The next text has commas, and full stops.");
    }

    #[test]
    fn an_echo_in_a_long_recording_gives_way_to_what_was_said() {
        let line = |start_ms, end_ms, text: &str| Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: text.into(),
            speaker_id: None,
        };
        let echo = line(10_000, 16_000, "次の文章は、読点を付けます。");
        assert!(is_echo(&echo, &[(0, 9_000), (10_500, 15_000)], "ja"));
        // A cough.
        assert!(!is_echo(&echo, &[(0, 9_000), (12_000, 12_800)], "ja"));
        let said = line(10_000, 16_000, "駅の前で待っています。");
        assert!(!is_echo(&said, &[(10_500, 15_000)], "ja"));
        assert!(replaces_echo(&echo, std::slice::from_ref(&said), "ja"));
        assert!(!replaces_echo(&echo, &[], "ja"));
        // Most of this line was said, and the second try lost it.
        let more = "次の文章には、句読点を付けます。それから駅の前で待っている人に、地図と切符を渡してください。";
        let more = line(10_000, 22_000, more);
        assert!(!replaces_echo(&more, std::slice::from_ref(&said), "ja"));
        // The echo can be only a part of the text before the audio.
        let beside = line(10_000, 14_000, "句読点を付けます。駅の前で待っています。");
        assert!(replaces_echo(&beside, &[said], "ja"));
        let lost = line(10_000, 14_000, "駅の前です。");
        assert!(!replaces_echo(&beside, &[lost], "ja"));
    }

    #[test]
    fn a_part_of_the_text_before_the_audio_is_noticed() {
        for text in [
            "次の文章には、句読点を付けます。",
            "詳しくは、句読点を付けます。",
            "文章は、句読点を付けます。",
            "次の文章は、",
            "次の文章は、読点を付けます。",
        ] {
            assert!(echoes(text, "ja"), "{text}");
        }
        for text in [
            "",
            "はい。",
            "この文章には誤りがあります。",
            "気を付けます。",
            "はい、名前を付けます。",
            "次の会議は三時からです。",
            "次の文章に名前を付けます。",
            "次の文章に丸を付けます。",
            "次に点を付けます。",
        ] {
            assert!(!echoes(text, "ja"), "{text}");
        }
        assert!(echoes("The next text has commas.", "en"));
        assert!(!echoes("The next train is late.", "en"));
        assert!(!echoes("Please text me the next time you are here.", "en"));
    }

    #[test]
    fn a_running_recording_is_cut_in_its_last_long_pause() {
        let second = 16_000;
        let pad = VAD_PAD_MS as usize * 16;
        let spoken = |from: usize, to: usize| (from * second / 10 - pad, to * second / 10 + pad);
        // Speech from 0.5 to 4 s, 5 to 9 s and 9.5 to 12 s.
        let speech = [spoken(5, 40), spoken(50, 90), spoken(95, 120)];
        let cut = |total: usize, min: usize| {
            cut_in_last_pause(&speech, total * second / 10, min * second / 10)
        };
        // The half second at 9 s is too short, and the recording ends with speech.
        assert_eq!(cut(122, 20), Some(45 * second / 10));
        assert_eq!(cut(122, 50), None);
        // The user is silent since 12 s.
        assert_eq!(cut(130, 50), Some(125 * second / 10));
        // Nobody has spoken yet. The end may be the start of a word.
        let silent = cut_in_last_pause(&[], 10 * second, 8 * second);
        assert_eq!(silent, Some(10 * second - 350 * 16));
        assert_eq!(cut_in_last_pause(&[], 8 * second, 8 * second), None);
    }

    #[test]
    fn a_minute_without_a_long_pause_is_cut_in_the_longest_one() {
        let second = 16_000;
        let pad = VAD_PAD_MS as usize * 16;
        // Pauses of 0.1 s at 5 s, 0.6 s at 30 s and 0.5 s at 50 s. The padding fills the first one.
        let speech = [
            (0, 5 * second + pad),
            (5 * second + pad, 30 * second + pad),
            (30 * second + 9600 - pad, 50 * second + pad),
            (50 * second + 8000 - pad, 61 * second),
        ];
        let cut =
            |total: usize, min: usize| cut_in_last_pause(&speech, total * second, min * second);
        assert_eq!(cut(59, 8), None);
        assert_eq!(cut(61, 8), Some(30 * second + 800));
        assert_eq!(cut(61, 40), Some(50 * second + 800));
        assert_eq!(cut(61, 55), None);
        // Without any pause the quietest moment has to do.
        assert_eq!(cut_in_last_pause(&[(0, 90 * second)], 90 * second, 0), None);
        let mut music = vec![0.5; 61 * second];
        for (quiet, volume) in [(5, 0.0), (20, -0.1), (40, 0.2)] {
            music[quiet * second..][..1600].fill(volume);
        }
        assert_eq!(quietest_moment(&music, 8 * second), Some(20 * second + 800));
        assert_eq!(quietest_moment(&music[..59 * second], 8 * second), None);
    }

    #[test]
    fn decoder_choices_reach_whisper_with_the_requested_search_width() {
        let greedy = format!("{:?}", FullParams::new(DecodingStrategy::Greedy.sampling()));
        let beam = format!(
            "{:?}",
            FullParams::new(DecodingStrategy::BeamSearch5.sampling())
        );
        assert!(greedy.contains("strategy: 0,"), "{greedy}");
        assert!(greedy.contains("best_of: 1"), "{greedy}");
        assert!(beam.contains("strategy: 1,"), "{beam}");
        assert!(beam.contains("beam_size: 5"), "{beam}");
    }

    /// This short public Japanese excerpt makes unrestricted detection select Chinese.
    /// Restricting candidates does not promise that an ambiguous excerpt selects Japanese.
    #[test]
    #[ignore = "requires pinned public short-tail WAV and local GPU/models; see ADR-0039"]
    fn auto_language_restricts_an_ambiguous_public_tail() {
        use sha2::{Digest, Sha256};
        let audio = std::env::var("MOJIROKU_TEST_LANGUAGE_WAV").unwrap();
        let bytes = std::fs::read(&audio).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes)),
            "9273720d8c41f5f49729aee40551d5d5a3643bd98fed5e4dea68d14c1f48f50c"
        );
        let pcm = crate::audio::decode_to_pcm16k_mono(&audio).unwrap();
        let tail = &pcm[101_760..117_760];
        let models = PathBuf::from(std::env::var("MOJIROKU_TEST_MODELS").unwrap());
        let vad = models.join(crate::models::DEFAULT_VAD_MODEL);
        let engine = WhisperStt::load(
            models.join(crate::models::DEFAULT_WHISPER_MODEL),
            Some(vad.clone()),
        )
        .unwrap()
        .with_required_vad();
        crate::ffi_guard::guard("public short-language detection", || {
            let (filtered, _) = vad_filter(&vad.to_string_lossy(), tail).unwrap();
            assert!(!filtered.is_empty());
            let mut state = engine.ctx.create_state().unwrap();
            state.pcm_to_mel(&filtered, 4).unwrap();
            let (unrestricted, _) = state.lang_detect(0, 4).unwrap();
            assert_eq!(whisper_rs::get_lang_str(unrestricted), Some("zh"));
        })
        .unwrap();
        let transcript = engine.transcribe(tail, None).unwrap();
        assert!(matches!(transcript.language.as_deref(), Some("ja" | "en")));
    }

    fn language_probabilities(japanese: f32, english: f32) -> Vec<f32> {
        let mut probabilities = vec![0.0; whisper_rs::get_lang_max_id() as usize + 1];
        probabilities[whisper_rs::get_lang_id("ja").unwrap() as usize] = japanese;
        probabilities[whisper_rs::get_lang_id("en").unwrap() as usize] = english;
        probabilities
    }

    #[test]
    fn auto_language_ignores_higher_unsupported_language_probabilities() {
        for unsupported in ["ko", "zh"] {
            for (ja, en, expected) in [(0.08, 0.02, "ja"), (0.02, 0.08, "en")] {
                let mut probabilities = language_probabilities(ja, en);
                probabilities[whisper_rs::get_lang_id(unsupported).unwrap() as usize] = 0.9;
                for automatic in [None, Some("auto"), Some("")] {
                    let language =
                        resolve_language(automatic, || Ok(probabilities.clone())).unwrap();
                    assert_eq!(language, expected);
                    let mut params = FullParams::new(DecodingStrategy::Greedy.sampling());
                    configure_decoder(&mut params, language, &[]);
                    assert!(!format!("{params:?}").contains("language: 0x0"));
                }
            }
        }
    }

    #[test]
    fn explicit_language_does_not_detect_or_override_the_choice() {
        for language in ["ja", "en"] {
            assert_eq!(
                resolve_language(Some(language), || panic!("must not detect")).unwrap(),
                language
            );
        }
    }

    #[test]
    fn invalid_language_evidence_fails_without_unconstrained_fallback() {
        assert!(select_meeting_language(&[]).is_err());
        for (ja, en) in [
            (0.0, 0.0),
            (f32::NAN, 0.4),
            (0.4, f32::INFINITY),
            (-0.1, 0.4),
            (0.4, 1.1),
        ] {
            assert!(select_meeting_language(&language_probabilities(ja, en)).is_err());
        }
        assert!(resolve_language(None, || Err(CoreError::Model("detect failed".into()))).is_err());
        assert_eq!(
            select_meeting_language(&language_probabilities(0.5, 0.5)).unwrap(),
            "en"
        );
    }

    /// Map 0–2000 ms to 1000–3000 ms and 2000–3500 ms to 8000–9500 ms.
    /// VAD removed silence from 3000 to 8000 ms.
    fn sample_map() -> Vec<TimeSpan> {
        vec![
            TimeSpan {
                filtered_start_ms: 0,
                orig_start_ms: 1000,
                dur_ms: 2000,
            },
            TimeSpan {
                filtered_start_ms: 2000,
                orig_start_ms: 8000,
                dur_ms: 1500,
            },
        ]
    }

    /// At 16 kHz each millisecond contains 16 samples.
    const SPMS: usize = 16;

    #[test]
    fn padded_ranges_disjoint_segments_get_full_padding() {
        // Two well-separated spans at 1000–2000 and 5000–6000 ms.
        let r = padded_sample_ranges(&[(1000, 2000), (5000, 6000)], 10_000 * SPMS);
        assert_eq!(
            r,
            vec![(800 * SPMS, 2200 * SPMS), (4800 * SPMS, 6200 * SPMS),]
        );
    }

    #[test]
    fn padded_ranges_do_not_duplicate_overlapping_padding() {
        // A 300 ms gap is shorter than two 200 ms pads.
        let r = padded_sample_ranges(&[(1000, 2100), (2400, 3000)], 10_000 * SPMS);
        assert_eq!(
            r,
            vec![
                (800 * SPMS, 2300 * SPMS),
                (2300 * SPMS, 3200 * SPMS), // Start at the previous end (2300), skipping overlapping padding.
            ]
        );
        // No shared samples.
        assert!(r[0].1 <= r[1].0);
    }

    #[test]
    fn padded_ranges_clamp_to_total_and_skip_empty() {
        // Clamp at the end and skip empty spans.
        let total = 2000 * SPMS;
        let r = padded_sample_ranges(&[(1000, 2500), (2600, 2900)], total);
        assert_eq!(r, vec![(800 * SPMS, total)]);
    }

    #[test]
    fn only_padding_that_is_surely_there_is_left_out_of_the_speech() {
        let speech = |segs_ms: &[(u64, u64)], total_ms: usize| {
            let pcm = vec![0.0; total_ms * SPMS];
            let (_, map) = concat_ranges(&pcm, &padded_sample_ranges(segs_ms, pcm.len()));
            let talks = without_padding(&map, total_ms as u64);
            talks.iter().map(|(start, end)| end - start).sum::<u64>()
        };
        assert_eq!(speech(&[(500, 900)], 2000), 400);
        // Somebody who spoke from the press to the release: nothing is known to be padding.
        assert_eq!(speech(&[(100, 1200)], 1300), 1300);
        assert_eq!(speech(&[(500, 900), (1500, 1800)], 2300), 400 + 300);
        // A short pause between two spans counts, because the padding there may be speech.
        assert_eq!(speech(&[(500, 900), (1200, 1500)], 2000), 1000);
        assert_eq!(speech(&[(500, 1050), (1110, 1660)], 2500), 1160);
    }

    #[test]
    fn maps_interior_points() {
        let m = sample_map();
        assert_eq!(filtered_ms_to_original(&m, 0, false), 1000);
        assert_eq!(filtered_ms_to_original(&m, 500, false), 1500);
        assert_eq!(filtered_ms_to_original(&m, 2500, true), 8500);
    }

    #[test]
    fn boundary_start_goes_next_end_stays_prev() {
        // At filtered time 2000, starts use the next span and ends use the previous span.
        let m = sample_map();
        assert_eq!(filtered_ms_to_original(&m, 2000, false), 8000);
        assert_eq!(filtered_ms_to_original(&m, 2000, true), 3000);
    }

    #[test]
    fn segment_ending_at_boundary_does_not_cross_silence() {
        // Regression test for mapping an end at 2000 to 8000.
        let m = sample_map();
        let start = filtered_ms_to_original(&m, 1500, false); // orig 1000+1500
        let end = filtered_ms_to_original(&m, 2000, true); // Boundary maps to previous end
        assert_eq!((start, end), (2500, 3000));
        assert!(end - start < 5000, "終了が無音ギャップをまたいでいる");
    }

    #[test]
    fn clamps_beyond_filtered_length() {
        // Clamp beyond 3500 to the final end at 9500.
        let m = sample_map();
        assert_eq!(filtered_ms_to_original(&m, 5000, true), 9500);
        assert_eq!(filtered_ms_to_original(&m, 5000, false), 9500);
    }

    #[test]
    fn empty_map_is_identity() {
        assert_eq!(filtered_ms_to_original(&[], 1234, false), 1234);
        assert_eq!(filtered_ms_to_original(&[], 1234, true), 1234);
    }

    #[test]
    fn remap_is_monotonic_nondecreasing() {
        let m = sample_map();
        for at_end in [false, true] {
            let mut prev = 0u64;
            for t in 0..=4000 {
                let v = filtered_ms_to_original(&m, t, at_end);
                assert!(
                    v >= prev,
                    "non-monotonic at t={t} (at_end={at_end}): {v} < {prev}"
                );
                prev = v;
            }
        }
    }

    /// Same audio as `sample_map`, but with the 1 s silence gap `concat_ranges` inserts:
    /// filtered 0-2000 → orig 1000-3000, gap 2000-3000, filtered 3000-4500 → orig 8000-9500.
    fn gap_map() -> Vec<TimeSpan> {
        vec![
            TimeSpan {
                filtered_start_ms: 0,
                orig_start_ms: 1000,
                dur_ms: 2000,
            },
            TimeSpan {
                filtered_start_ms: 3000,
                orig_start_ms: 8000,
                dur_ms: 1500,
            },
        ]
    }

    #[test]
    fn gap_start_snaps_to_next_span_end_snaps_to_previous() {
        let m = gap_map();
        // Inside the inserted gap: a segment start belongs to the next utterance, a segment end
        // to the previous one. Neither may land in the removed 3000-8000 silence.
        assert_eq!(filtered_ms_to_original(&m, 2500, false), 8000);
        assert_eq!(filtered_ms_to_original(&m, 2500, true), 3000);
        // Gap edges behave like the old contiguous boundary. The gap's first sample is an exact
        // hit whisper can produce (10 ms units); a start there must not stay at the previous end.
        assert_eq!(filtered_ms_to_original(&m, 2000, false), 8000);
        assert_eq!(filtered_ms_to_original(&m, 2000, true), 3000);
        assert_eq!(filtered_ms_to_original(&m, 3000, false), 8000);
        assert_eq!(filtered_ms_to_original(&m, 3000, true), 3000);
        // Interior points are unaffected.
        assert_eq!(filtered_ms_to_original(&m, 3500, false), 8500);
        assert_eq!(filtered_ms_to_original(&m, 4500, true), 9500);
    }

    #[test]
    fn gap_remap_is_monotonic_nondecreasing() {
        let m = gap_map();
        for at_end in [false, true] {
            let mut prev = 0u64;
            for t in 0..=5000 {
                let v = filtered_ms_to_original(&m, t, at_end);
                assert!(
                    v >= prev,
                    "non-monotonic at t={t} (at_end={at_end}): {v} < {prev}"
                );
                prev = v;
            }
        }
    }

    #[test]
    fn gap_only_segment_keeps_its_duration_on_the_next_span() {
        let m = gap_map();
        // Both endpoints inside the inserted gap: start would snap to 8000, end back to 3000.
        // The segment is re-anchored at the next span with whisper's own 600 ms duration, so
        // SRT cues and overlap-based speaker assignment still see a real interval.
        assert_eq!(remap_segment(&m, 2200, 2800), (8000, 8600));
        // A zero-length whisper segment stays zero-length (unchanged behaviour without gaps).
        assert_eq!(remap_segment(&m, 2500, 2500), (8000, 8000));
        // The carried duration is clamped to the next span.
        let short_next = vec![
            TimeSpan {
                filtered_start_ms: 0,
                orig_start_ms: 1000,
                dur_ms: 2000,
            },
            TimeSpan {
                filtered_start_ms: 3000,
                orig_start_ms: 8000,
                dur_ms: 300,
            },
        ];
        assert_eq!(remap_segment(&short_next, 2100, 2900), (8000, 8300));
        // Segments that touch speech on either side are unaffected.
        assert_eq!(remap_segment(&m, 1500, 2500), (2500, 3000));
        assert_eq!(remap_segment(&m, 2500, 3500), (8000, 8500));
        assert_eq!(remap_segment(&m, 500, 4000), (1500, 9000));
    }

    #[test]
    fn remapped_segments_never_invert() {
        let m = gap_map();
        for s in (0..=5000).step_by(50) {
            for e in (s..=5000).step_by(50) {
                let (os, oe) = remap_segment(&m, s, e);
                assert!(os <= oe, "inverted: [{s},{e}] -> [{os},{oe}]");
            }
        }
    }

    #[test]
    fn concat_inserts_silence_between_separated_ranges_only() {
        let pcm: Vec<f32> = (0..10_000 * SPMS).map(|i| i as f32).collect();
        let gap = VAD_GAP_MS as usize * SPMS;
        // Three ranges: the second is adjacent to the first (clamped padding), the third is not.
        let ranges = [
            (800 * SPMS, 2300 * SPMS),
            (2300 * SPMS, 3200 * SPMS),
            (5000 * SPMS, 6000 * SPMS),
        ];
        let (filtered, map) = concat_ranges(&pcm, &ranges);

        let speech: usize = ranges.iter().map(|&(a, b)| b - a).sum();
        assert_eq!(filtered.len(), speech + gap, "exactly one gap");
        assert_eq!(map.len(), 3);
        assert_eq!(map[0].filtered_start_ms, 0);
        assert_eq!(map[1].filtered_start_ms, 1500, "adjacent range: no gap");
        assert_eq!(
            map[2].filtered_start_ms,
            1500 + 900 + VAD_GAP_MS,
            "separated range: after the gap"
        );
        assert_eq!((map[2].orig_start_ms, map[2].dur_ms), (5000, 1000));
        // The gap is digital silence and the speech samples are copied verbatim.
        let gap_start = 2400 * SPMS;
        assert!(filtered[gap_start..gap_start + gap]
            .iter()
            .all(|&x| x == 0.0));
        assert_eq!(filtered[gap_start + gap], (5000 * SPMS) as f32);
        assert_eq!(filtered[0], (800 * SPMS) as f32);
    }

    #[test]
    fn concat_without_ranges_is_empty() {
        let pcm = vec![0.5f32; 16_000];
        let (filtered, map) = concat_ranges(&pcm, &[]);
        assert!(filtered.is_empty());
        assert!(map.is_empty());
    }
}
