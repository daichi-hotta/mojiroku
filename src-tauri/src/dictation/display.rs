//! A small display at the bottom of the screen: dictation listens, works, or could not type.
//!
//! It is a native panel because it must not take the keyboard from the app that gets the text, and
//! because it has to show over a full-screen app too. A window of Tauri does neither.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSBox, NSBoxType, NSColor, NSFont, NSPanel, NSScreen,
    NSStatusWindowLevel, NSTextField, NSTitlePosition, NSView, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tauri::AppHandle;

use super::looks::Look;
use super::shapes::Shape;
use super::voiceprint::{Ear, Ink, Picture, Voice, HEIGHT, LONGER, ROLLED_UP, WIDTH, WORD_LEFT};
use super::WHISPER_RATE;
use crate::mic::MemoryReader;

const FRAME: Duration = Duration::from_millis(33);
/// While the display comes, rolls up and goes, which takes only a moment.
const SHORT_FRAME: Duration = Duration::from_millis(16);
/// Without a text it goes away in this time.
const FADE: f64 = 0.12;
const MARGIN: f64 = 14.0;
/// A longer message continues on the next line.
const TEXT_WIDTH: f64 = 380.0;
const ABOVE_THE_EDGE: f64 = 28.0;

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

/// A person who turned motion off sees the picture stand still, and it does not close.
fn is_calm() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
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

enum Frame {
    /// With the word beside it. Without a new one the last word stays, as bright as the picture says.
    Picture(&'static str, Picture),
    Message(&'static str),
    /// What is there now, only this bright.
    Fading(f64),
}

fn reading_time(text: &str) -> Duration {
    Duration::from_millis(2000 + 70 * text.chars().count() as u64).min(Duration::from_secs(8))
}

struct Panel {
    window: Retained<NSPanel>,
    background: Retained<NSBox>,
    label: Retained<NSTextField>,
    dots: Retained<DotsView>,
    /// `None` when nothing is shown.
    shown: Option<Shown>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    /// With the word that was set last.
    Picture(&'static str),
    Message(&'static str),
}

thread_local! {
    /// Only on the main thread. Made for the first dictation and kept.
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn draw(frame: Option<Frame>) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    PANEL.with_borrow_mut(|panel| match frame {
        Some(frame) => panel
            .get_or_insert_with(|| Panel::new(main))
            .draw(frame, main),
        None => {
            if let Some(panel) = panel {
                panel.window.orderOut(None);
                panel.shown = None;
            }
        }
    });
}

impl Panel {
    fn new(main: MainThreadMarker) -> Self {
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(main),
            NSRect::ZERO,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setLevel(NSStatusWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.setIgnoresMouseEvents(true);
        // A panel would go away as soon as another app is in front, which is always the case here.
        window.setHidesOnDeactivate(false);
        // Nor with the windows of mojiroku, when the user hides them.
        window.setCanHide(false);
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        // Its shape changes with every frame when it closes, and a shadow would lag behind.
        window.setHasShadow(false);

        // The same dark colors on a light and on a dark screen: it lies over a foreign app.
        let background = NSBox::initWithFrame(NSBox::alloc(main), NSRect::ZERO);
        background.setBoxType(NSBoxType::Custom);
        background.setTitlePosition(NSTitlePosition::NoTitle);
        background.setFillColor(&NSColor::colorWithWhite_alpha(0.1, 0.94));
        background.setBorderColor(&NSColor::colorWithWhite_alpha(0.23, 1.0));
        background.setBorderWidth(1.0);
        let label = NSTextField::wrappingLabelWithString(&NSString::new(), main);
        label.setSelectable(false);
        let dots = DotsView::new(main);
        let content = NSView::initWithFrame(NSView::alloc(main), NSRect::ZERO);
        content.addSubview(&background);
        content.addSubview(&label);
        content.addSubview(&dots);
        window.setContentView(Some(&content));
        Self {
            window,
            background,
            label,
            dots,
            shown: None,
        }
    }

    fn draw(&mut self, frame: Frame, main: MainThreadMarker) {
        match frame {
            Frame::Message(text) if self.shown != Some(Shown::Message(text)) => {
                self.shown = Some(Shown::Message(text));
                self.set_label(text, 13.0, 1.0);
                let size = self.label.sizeThatFits(NSSize::new(TEXT_WIDTH, f64::MAX));
                let (width, height) = (size.width.ceil(), size.height.ceil());
                self.label.setFrame(rect(MARGIN, 9.0, width, height));
                self.dots.setHidden(true);
                self.window.setAlphaValue(1.0);
                self.label.setAlphaValue(1.0);
                self.place(width + 2.0 * MARGIN, height + 18.0, main);
                self.set_background(width + 2.0 * MARGIN);
                self.window.orderFrontRegardless();
            }
            Frame::Message(_) => {}
            Frame::Picture(word, picture) => {
                let last = match self.shown {
                    Some(Shown::Picture(last)) => last,
                    _ => {
                        self.dots.setHidden(false);
                        self.dots.setFrame(rect(0.0, 0.0, WIDTH + LONGER, HEIGHT));
                        self.place(WIDTH + LONGER, HEIGHT, main);
                        ""
                    }
                };
                if !word.is_empty() && word != last {
                    self.set_label(word, 11.0, 0.7);
                    let size = self.label.sizeThatFits(NSSize::new(TEXT_WIDTH, f64::MAX));
                    let size = NSSize::new(size.width.ceil(), size.height.ceil());
                    self.label.setFrameSize(size);
                }
                let left = WORD_LEFT + LONGER / 2.0 + picture.word_x;
                let bottom = (HEIGHT - self.label.frame().size.height) / 2.0;
                self.label.setFrameOrigin(NSPoint::new(left, bottom));
                let word = if word.is_empty() { last } else { word };
                self.shown = Some(Shown::Picture(word));
                self.label.setAlphaValue(picture.word_alpha);
                self.set_background(picture.width);
                self.window.setAlphaValue(picture.alpha);
                self.dots.show(picture);
                self.window.orderFrontRegardless();
            }
            Frame::Fading(share) => {
                let alpha = self.window.alphaValue().min(share);
                self.window.setAlphaValue(alpha);
            }
        }
    }

    fn set_label(&self, text: &str, size: f64, white: f64) {
        self.label.setStringValue(&NSString::from_str(text));
        self.label.setFont(Some(&NSFont::systemFontOfSize(size)));
        let color = NSColor::colorWithWhite_alpha(white, 1.0);
        self.label.setTextColor(Some(&color));
    }

    /// In the middle of the window, with round ends on one line and round corners on more.
    fn set_background(&self, width: f64) {
        let size = self.window.frame().size;
        let left = (size.width - width) / 2.0;
        self.background
            .setFrame(rect(left, 0.0, width, size.height));
        let round = (size.height / 2.0).min(width / 2.0).min(22.0);
        self.background.setCornerRadius(round);
    }

    /// Puts the window in the middle of the screen with the keyboard.
    fn place(&self, width: f64, height: f64, main: MainThreadMarker) {
        let free = match NSScreen::mainScreen(main) {
            Some(screen) => screen.visibleFrame(),
            None => return,
        };
        let x = free.origin.x + (free.size.width - width) / 2.0;
        self.window.setFrame_display(
            rect(x.round(), free.origin.y + ABOVE_THE_EDGE, width, height),
            true,
        );
    }
}

define_class!(
    // SAFETY: NSView may be subclassed, and `DotsView` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MojirokuDotsView"]
    #[ivars = RefCell<Option<Picture>>]
    struct DotsView;

    impl DotsView {
        /// `Picture` counts from the top.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _: NSRect) {
            if let Some(picture) = &*self.ivars().borrow() {
                fill(picture);
            }
        }
    }
);

impl DotsView {
    fn new(main: MainThreadMarker) -> Retained<Self> {
        let view = Self::alloc(main).set_ivars(RefCell::new(None));
        // SAFETY: the designated initializer of NSView.
        unsafe { msg_send![super(view), initWithFrame: NSRect::ZERO] }
    }

    fn show(&self, picture: Picture) {
        self.ivars().replace(Some(picture));
        self.setNeedsDisplay(true);
    }
}

fn fill(picture: &Picture) {
    let middle = (WIDTH + LONGER) / 2.0;
    let left = middle - WIDTH / 2.0;
    for dot in picture.dots.iter().filter(|dot| dot.alpha > 0.02) {
        color(dot.ink, dot.alpha).setFill();
        let (x, y) = (left + dot.x - dot.radius, dot.y - dot.radius);
        let square = rect(x, y, 2.0 * dot.radius, 2.0 * dot.radius);
        NSBezierPath::bezierPathWithOvalInRect(square).fill();
    }
    if let Some(height) = picture.cursor {
        color(Ink::Clay, 1.0).setFill();
        let bar = rect(middle - 1.1, (HEIGHT - height) / 2.0, 2.2, height);
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bar, 1.1, 1.1).fill();
    }
}

/// The colors of the app: clay is live, moss is finished.
fn color(ink: Ink, alpha: f64) -> Retained<NSColor> {
    let (red, green, blue) = match ink {
        Ink::Paper => (247.0, 243.0, 237.0),
        Ink::Moss => (143.0, 184.0, 168.0),
        Ink::Clay => (207.0, 125.0, 76.0),
    };
    NSColor::colorWithSRGBRed_green_blue_alpha(red / 255.0, green / 255.0, blue / 255.0, alpha)
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}
