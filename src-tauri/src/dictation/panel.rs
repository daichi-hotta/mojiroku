//! The window of the display on the Mac (`display.rs`).
//!
//! It is a native panel because it must not take the keyboard from the app that gets the text, and
//! because it has to show over a full-screen app too. A window of Tauri does neither.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSBox, NSBoxType, NSColor, NSFont, NSPanel, NSScreen,
    NSStatusWindowLevel, NSTextField, NSTitlePosition, NSView, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::display::{Frame, Shown, ABOVE_THE_EDGE, MARGIN, TEXT_WIDTH};
use super::voiceprint::{Ink, Picture, HEIGHT, LONGER, WIDTH, WORD_LEFT};

/// A person who turned motion off sees the picture stand still, and it does not close.
pub(super) fn is_calm() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

struct Panel {
    window: Retained<NSPanel>,
    background: Retained<NSBox>,
    label: Retained<NSTextField>,
    dots: Retained<DotsView>,
    /// `None` when nothing is shown.
    shown: Option<Shown>,
}

thread_local! {
    /// Only on the main thread. Made for the first dictation and kept.
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

/// Only on the main thread. `None` takes the display away.
pub(super) fn draw(frame: Option<Frame>) {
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
