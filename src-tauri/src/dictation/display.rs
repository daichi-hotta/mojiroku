//! A small display at the bottom of the screen: dictation listens, works, or could not type. What it
//! shows is decided here, and `panel.rs` draws it.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tauri::AppHandle;

use super::looks::Look;
use super::panel::{draw, is_calm};
use super::shapes::Shape;
use super::voiceprint::{Ear, Picture, Voice, ROLLED_UP};
use super::WHISPER_RATE;
use crate::mic::MemoryReader;

const FRAME: Duration = Duration::from_millis(33);
/// While the display comes, rolls up and goes, which takes only a moment.
const SHORT_FRAME: Duration = Duration::from_millis(16);
/// Without a text it goes away in this time.
const FADE: f64 = 0.12;
pub(super) const MARGIN: f64 = 14.0;
/// A longer message continues on the next line.
pub(super) const TEXT_WIDTH: f64 = 380.0;
pub(super) const ABOVE_THE_EDGE: f64 = 28.0;

/// Goes up with every new content, so that the thread of an older one ends without a trace.
static NEWEST: AtomicU64 = AtomicU64::new(0);

/// The last recording, with the time of its release. It rolls up while Whisper works.
static VOICE: Mutex<(Voice, Option<Instant>)> =
    Mutex::new((Voice::new(Look::Landscape, Shape::Globe), None));
/// How many recordings there were before this one.
static RECORDINGS: AtomicUsize = AtomicUsize::new(0);

/// Until when the user reads the last message.
static READ_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

pub(super) enum Content {
    Nothing,
    /// The key is down, and the microphone does not listen yet.
    Opening,
    /// The picture follows the voice.
    Listening {
        word: &'static str,
        /// Another word after this time. Only for a recording that goes on without the key, which has
        /// longer words.
        last_minute: Option<(Duration, &'static str)>,
        microphone: MemoryReader,
        /// How many samples are transcribed already.
        transcribed: Arc<AtomicUsize>,
    },
    Working(&'static str),
    /// The text was typed. Goes away by itself.
    Done,
    /// Goes away by itself.
    Message(&'static str),
}

/// Shows this instead of what is there now.
pub(super) fn show(app: &AppHandle, content: Content) {
    let turn = NEWEST.fetch_add(1, Ordering::SeqCst) + 1;
    // Not on the thread below: one that starts late would undo what a newer content has begun.
    begin(&content);
    let is_newest = move || NEWEST.load(Ordering::SeqCst) == turn;
    let app = app.clone();
    let draw = move |frame: Option<Frame>| {
        let _ = app.run_on_main_thread(move || {
            if is_newest() {
                draw(frame);
            }
        });
    };
    std::thread::spawn(move || {
        let started = Instant::now();
        let calm = is_calm();
        let mut ear = Ear::new();
        while is_newest() {
            let frame = match &content {
                Content::Nothing => match started.elapsed().as_secs_f64() / FADE {
                    share if share < 1.0 => Frame::Fading(1.0 - share),
                    _ => return draw(None),
                },
                Content::Opening => {
                    let secs = match calm {
                        true => 1.0,
                        false => started.elapsed().as_secs_f64(),
                    };
                    Frame::Picture("", last_voice().0.opening(secs))
                }
                Content::Listening {
                    word,
                    last_minute,
                    microphone,
                    transcribed,
                } => {
                    let (samples, rate) = microphone.latest(FRAME);
                    let voice = &mut last_voice().0;
                    let now = started.elapsed().as_secs_f64();
                    voice.push(now, ear.heights(now, &samples, rate));
                    voice.transcribed =
                        transcribed.load(Ordering::Relaxed) as f64 / f64::from(WHISPER_RATE);
                    let last = last_minute.filter(|(after, _)| started.elapsed() >= *after);
                    Frame::Picture(last.map_or(word, |(_, last)| last), voice.speaking())
                }
                Content::Working(word) => {
                    let (voice, released) = &*last_voice();
                    let secs = match calm {
                        true => 1.0,
                        false => since(*released),
                    };
                    Frame::Picture(word, voice.rolled_up(secs))
                }
                Content::Done => {
                    let (voice, released) = &*last_voice();
                    let done = started.elapsed().as_secs_f64();
                    match voice.closing(since(*released), done) {
                        Some(Picture { alpha, .. }) if calm => {
                            let still = voice.rolled_up(1.0);
                            Frame::Picture("", Picture { alpha, ..still })
                        }
                        Some(picture) => Frame::Picture("", picture),
                        None => return draw(None),
                    }
                }
                Content::Message(text) if started.elapsed() < reading_time(text) => {
                    Frame::Message(text)
                }
                Content::Message(_) => return draw(None),
            };
            draw(Some(frame));
            std::thread::sleep(match content {
                Content::Nothing | Content::Opening | Content::Done => SHORT_FRAME,
                Content::Working(_) if started.elapsed().as_secs_f64() < ROLLED_UP => SHORT_FRAME,
                _ => FRAME,
            });
        }
    });
}

/// Whether there is a message that the user still reads.
pub(super) fn is_read() -> bool {
    let until = READ_UNTIL.lock().unwrap_or_else(PoisonError::into_inner);
    until.is_some_and(|until| Instant::now() < until)
}

/// A release is the start of the way into the next shape.
fn begin(content: &Content) {
    *READ_UNTIL.lock().unwrap_or_else(PoisonError::into_inner) = match content {
        Content::Message(text) => Some(Instant::now() + reading_time(text)),
        _ => None,
    };
    let (voice, released) = &mut *last_voice();
    match content {
        Content::Opening => {
            // A key press without a dictation shows no shape, so the next one gets the same.
            let before = usize::from(released.take().is_some());
            let before = before + RECORDINGS.fetch_add(before, Ordering::Relaxed);
            *voice = Voice::after(before);
            // Its dots stay in their places, so it moves the least.
            if is_calm() {
                voice.look = Look::Ripple;
            }
        }
        Content::Listening { last_minute, .. } => voice.long_word = last_minute.is_some(),
        Content::Working(_) => *released = Some(Instant::now()),
        _ => {}
    }
}

fn last_voice() -> MutexGuard<'static, (Voice, Option<Instant>)> {
    VOICE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn since(released: Option<Instant>) -> f64 {
    released.map_or(0.0, |released| released.elapsed().as_secs_f64())
}

pub(super) enum Frame {
    /// With the word beside it. Without a new one the last word stays, as bright as the picture says.
    Picture(&'static str, Picture),
    Message(&'static str),
    /// What is there now, only this bright.
    Fading(f64),
}

fn reading_time(text: &str) -> Duration {
    Duration::from_millis(2000 + 70 * text.chars().count() as u64).min(Duration::from_secs(8))
}

/// What the panel shows now.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Shown {
    /// With the word that was set last.
    Picture(&'static str),
    Message(&'static str),
}
