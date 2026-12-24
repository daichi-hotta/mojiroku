//! A small display at the bottom of the screen: dictation listens, works, or could not type.
//!
//! It is a native panel because it must not take the keyboard from the app that gets the text, and
//! because it has to show over a full-screen app too. A window of Tauri does neither.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBox, NSBoxType, NSColor, NSFont, NSPanel, NSScreen, NSStatusWindowLevel,
    NSTextField, NSTitlePosition, NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tauri::AppHandle;

use crate::mic::MemoryReader;

const FRAME: Duration = Duration::from_millis(60);
const BARS: usize = 7;
const BAR_WIDTH: f64 = 3.0;
const BAR_GAP: f64 = 3.0;
const BAR_HEIGHT: f64 = 18.0;
const MARGIN: f64 = 14.0;
/// A longer message continues on the next line.
const TEXT_WIDTH: f64 = 380.0;
const ABOVE_THE_EDGE: f64 = 28.0;

/// Goes up with every new content, so that the thread of an older one ends without a trace.
static NEWEST: AtomicU64 = AtomicU64::new(0);

pub(super) enum Content {
    Nothing,
    /// The bars follow the voice.
    Listening(&'static str, MemoryReader),
    Working(&'static str),
    /// Goes away by itself.
    Message(&'static str),
}

/// Shows this instead of what is there now.
pub(super) fn show(app: &AppHandle, content: Content) {
    let turn = NEWEST.fetch_add(1, Ordering::SeqCst) + 1;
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
        let mut levels = [0.0; BARS];
        let mut step = 0;
        while is_newest() {
            let frame = match &content {
                Content::Nothing => return draw(None),
                Content::Listening(text, microphone) => {
                    levels.rotate_left(1);
                    levels[BARS - 1] = height(microphone.take_peak());
                    Frame {
                        text,
                        bars: Some((levels, true)),
                    }
                }
                Content::Working(text) => Frame {
                    text,
                    bars: Some((wave(step), false)),
                },
                Content::Message(text) if started.elapsed() < reading_time(text) => {
                    Frame { text, bars: None }
                }
                Content::Message(_) => return draw(None),
            };
            draw(Some(frame));
            step += 1;
            std::thread::sleep(FRAME);
        }
    });
}

struct Frame {
    text: &'static str,
    /// Heights from 0 to 1, and whether the microphone is on.
    bars: Option<([f64; BARS], bool)>,
}

/// From a whisper at -50 dB to a loud voice at -8 dB.
fn height(peak: f32) -> f64 {
    let db = 20.0 * f64::from(peak).max(1e-6).log10();
    ((db + 50.0) / 42.0).clamp(0.0, 1.0)
}

fn wave(step: usize) -> [f64; BARS] {
    std::array::from_fn(|bar| 0.3 + 0.3 * (step as f64 * 0.35 - bar as f64 * 0.8).sin())
}

fn reading_time(text: &str) -> Duration {
    Duration::from_millis(2000 + 70 * text.chars().count() as u64).min(Duration::from_secs(8))
}

struct Panel {
    window: Retained<NSPanel>,
    background: Retained<NSBox>,
    label: Retained<NSTextField>,
    bars: Vec<Retained<NSBox>>,
    text: &'static str,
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
                panel.text = "";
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
        window.setHasShadow(true);

        // The same dark colors on a light and on a dark screen: it lies over a foreign app.
        let background = filled_box(&NSColor::colorWithWhite_alpha(0.1, 0.92), main);
        let label = NSTextField::wrappingLabelWithString(&NSString::new(), main);
        label.setSelectable(false);
        label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        label.setTextColor(Some(&NSColor::whiteColor()));
        let bars: Vec<_> = (0..BARS)
            .map(|_| {
                let bar = filled_box(&NSColor::whiteColor(), main);
                bar.setCornerRadius(BAR_WIDTH / 2.0);
                bar
            })
            .collect();
        let content = NSView::initWithFrame(NSView::alloc(main), NSRect::ZERO);
        content.addSubview(&background);
        content.addSubview(&label);
        for bar in &bars {
            content.addSubview(bar);
        }
        window.setContentView(Some(&content));
        Self {
            window,
            background,
            label,
            bars,
            text: "",
        }
    }

    fn draw(&mut self, frame: Frame, main: MainThreadMarker) {
        let left = match frame.bars {
            Some(_) => MARGIN + BARS as f64 * (BAR_WIDTH + BAR_GAP) + 6.0,
            None => MARGIN,
        };
        if frame.text != self.text {
            self.text = frame.text;
            self.lay_out(left, main);
            self.window.orderFrontRegardless();
        }
        let middle = self.window.frame().size.height / 2.0;
        for (i, bar) in self.bars.iter().enumerate() {
            bar.setHidden(frame.bars.is_none());
            let Some((heights, microphone)) = frame.bars else {
                continue;
            };
            let height = BAR_WIDTH + heights[i] * (BAR_HEIGHT - BAR_WIDTH);
            let color = match microphone {
                true => NSColor::systemRedColor(),
                false => NSColor::colorWithWhite_alpha(1.0, 0.7),
            };
            bar.setFillColor(&color);
            bar.setFrame(rect(
                MARGIN + i as f64 * (BAR_WIDTH + BAR_GAP),
                middle - height / 2.0,
                BAR_WIDTH,
                height,
            ));
        }
    }

    /// Fits the window around the text, in the middle of the screen with the keyboard.
    fn lay_out(&self, left: f64, main: MainThreadMarker) {
        self.label.setStringValue(&NSString::from_str(self.text));
        let text = self.label.sizeThatFits(NSSize::new(TEXT_WIDTH, f64::MAX));
        let (text_width, text_height) = (text.width.ceil(), text.height.ceil());
        let width = left + text_width + MARGIN;
        let height = text_height.max(BAR_HEIGHT) + 18.0;
        self.label.setFrame(rect(
            left,
            (height - text_height) / 2.0,
            text_width,
            text_height,
        ));
        self.background.setFrame(rect(0.0, 0.0, width, height));
        // Round ends on one line, round corners on more.
        self.background.setCornerRadius((height / 2.0).min(18.0));
        let Some(screen) = NSScreen::mainScreen(main) else {
            return;
        };
        let free = screen.visibleFrame();
        let x = free.origin.x + (free.size.width - width) / 2.0;
        self.window.setFrame_display(
            rect(x.round(), free.origin.y + ABOVE_THE_EDGE, width, height),
            true,
        );
        self.window.invalidateShadow();
    }
}

fn filled_box(color: &NSColor, main: MainThreadMarker) -> Retained<NSBox> {
    let filled = NSBox::initWithFrame(NSBox::alloc(main), NSRect::ZERO);
    filled.setBoxType(NSBoxType::Custom);
    filled.setTitlePosition(NSTitlePosition::NoTitle);
    filled.setBorderWidth(0.0);
    filled.setFillColor(color);
    filled
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_follow_the_voice() {
        assert_eq!(height(0.0), 0.0);
        assert_eq!(height(1.0), 1.0);
        assert!(height(0.02) < height(0.1));
        assert!((0..100).flat_map(wave).all(|h| (0.0..=1.0).contains(&h)));
    }
}
