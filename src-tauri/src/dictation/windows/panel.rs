//! The window of the display on Windows (`display.rs`).
//!
//! It never takes the keyboard from the app that gets the text, lets the mouse through, and lies above
//! all other windows. A window of Tauri with a web view in it would take the keyboard when it is shown.

use std::cell::RefCell;
use std::mem::size_of;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, DeleteDC, DeleteObject, DrawTextW,
    GdiFlush, GetMonitorInfoW, MonitorFromWindow, SelectObject, SetBkMode, SetTextColor,
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DIB_RGB_COLORS, DT_CALCRECT, DT_NOPREFIX, DT_WORDBREAK, HBITMAP, HDC, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTOPRIMARY, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetForegroundWindow, RegisterClassW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, UpdateLayeredWindow, HWND_TOPMOST, NONCLIENTMETRICSW,
    SPI_GETCLIENTAREAANIMATION, SPI_GETNONCLIENTMETRICS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::canvas::{Canvas, Color, Mask, Rect};
use super::display::{Frame, Shown, ABOVE_THE_EDGE, MARGIN, TEXT_WIDTH};
use super::voiceprint::{Ink, Picture, HEIGHT, LONGER, WIDTH, WORD_LEFT};

/// The dots per inch of a screen that shows everything in its natural size.
const NATURAL: f64 = 96.0;
/// The sizes of the letters. Those of Windows look smaller than those of the Mac.
const MESSAGE: f64 = 14.0;
const WORD: f64 = 12.0;

/// A person who turned motion off sees the picture stand still, and it does not close.
pub(super) fn is_calm() -> bool {
    let mut is_animated = windows::core::BOOL(1);
    let value = Some((&raw mut is_animated).cast());
    let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: Windows writes one BOOL.
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, value, flags) };
    read.is_ok() && !is_animated.as_bool()
}

/// A text and how it looks in the size of the screen.
struct Text {
    text: &'static str,
    scale: f64,
    mask: Mask,
}

struct Panel {
    window: HWND,
    canvas: Canvas,
    corner: POINT,
    label: Option<Text>,
    alpha: f64,
    /// `None` when nothing is shown.
    shown: Option<Shown>,
}

thread_local! {
    /// Only on the main thread. Made for the first dictation and kept.
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

/// Only on the main thread. `None` takes the display away.
pub(super) fn draw(frame: Option<Frame>) {
    PANEL.with_borrow_mut(|panel| {
        let Some(frame) = frame else {
            if let Some(panel) = panel {
                // SAFETY: a window of this thread.
                let _ = unsafe { ShowWindow(panel.window, SW_HIDE) };
                panel.shown = None;
            }
            return;
        };
        if panel.is_none() {
            match Panel::new() {
                Ok(new) => *panel = Some(new),
                Err(error) => eprintln!("dictation display: {error}"),
            }
        }
        if let Some(Err(error)) = panel.as_mut().map(|panel| panel.draw(frame)) {
            eprintln!("dictation display: {error}");
        }
    });
}

impl Panel {
    fn new() -> windows::core::Result<Self> {
        const CLASS: PCWSTR = w!("mojiroku dictation");
        unsafe extern "system" fn messages(
            window: HWND,
            message: u32,
            wide: windows::Win32::Foundation::WPARAM,
            long: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            DefWindowProcW(window, message, wide, long)
        }
        let class = WNDCLASSW {
            lpfnWndProc: Some(messages),
            lpszClassName: CLASS,
            ..Default::default()
        };
        // SAFETY: the class lives as long as the app. A second registration fails and changes nothing.
        let window = unsafe {
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                CLASS,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            window,
            canvas: Canvas::new(0.0, 0.0, 1.0),
            corner: POINT::default(),
            label: None,
            alpha: 1.0,
            shown: None,
        })
    }

    fn draw(&mut self, frame: Frame) -> windows::core::Result<()> {
        match frame {
            Frame::Message(text) if self.shown != Some(Shown::Message(text)) => {
                let screen = Screen::with_keyboard();
                let mask = text_mask(text, MESSAGE, TEXT_WIDTH, screen.scale)?;
                let width = mask.width as f64 / screen.scale + 2.0 * MARGIN;
                let height = mask.height as f64 / screen.scale + 18.0;
                self.place(width, height, &screen);
                self.draw_background(width, width, height);
                let white = Color([255.0; 3], 1.0);
                self.canvas.text(&mask, MARGIN, 9.0, white);
                self.alpha = 1.0;
                self.shown = Some(Shown::Message(text));
                self.update()?;
                self.bring_to_front()
            }
            Frame::Message(_) => Ok(()),
            Frame::Picture(word, picture) => {
                let last = match self.shown {
                    Some(Shown::Picture(last)) => Some(last),
                    _ => None,
                };
                if last.is_none() {
                    self.place(WIDTH + LONGER, HEIGHT, &Screen::with_keyboard());
                }
                let word = if word.is_empty() {
                    last.unwrap_or("")
                } else {
                    word
                };
                self.canvas.clear();
                self.draw_background(WIDTH + LONGER, picture.width, HEIGHT);
                self.draw_word(word, &picture)?;
                draw_picture(&mut self.canvas, &picture);
                self.alpha = picture.alpha;
                self.shown = Some(Shown::Picture(word));
                self.update()?;
                match last {
                    None => self.bring_to_front(),
                    Some(_) => Ok(()),
                }
            }
            Frame::Fading(share) if self.shown.is_some() => {
                self.alpha = self.alpha.min(share);
                self.update()
            }
            Frame::Fading(_) => Ok(()),
        }
    }

    fn draw_word(&mut self, word: &'static str, picture: &Picture) -> windows::core::Result<()> {
        if word.is_empty() {
            return Ok(());
        }
        let scale = self.canvas.scale;
        let is_new = |label: &Text| label.text != word || label.scale != scale;
        if self.label.as_ref().is_none_or(is_new) {
            self.label = Some(Text {
                text: word,
                scale,
                mask: text_mask(word, WORD, TEXT_WIDTH, scale)?,
            });
        }
        if let Some(Text { mask, .. }) = &self.label {
            let left = WORD_LEFT + LONGER / 2.0 + picture.word_x;
            let top = (HEIGHT - mask.height as f64 / scale) / 2.0;
            let grey = Color([255.0 * 0.7; 3], picture.word_alpha);
            self.canvas.text(mask, left, top, grey);
        }
        Ok(())
    }

    /// In the middle of the window, with round ends on one line and round corners on more. The same dark
    /// colors on a light and on a dark screen: it lies over a foreign app.
    fn draw_background(&mut self, window: f64, width: f64, height: f64) {
        let rect = Rect {
            x: (window - width) / 2.0,
            y: 0.0,
            width,
            height,
        };
        let round = (height / 2.0).min(width / 2.0).min(22.0);
        let gray = |white: f64, alpha: f64| Color([255.0 * white; 3], alpha);
        self.canvas.fill(rect, round, gray(0.1, 0.94));
        self.canvas.border(rect, round, 1.0, gray(0.23, 1.0));
    }

    /// Puts the window in the middle of the screen, above the taskbar.
    fn place(&mut self, width: f64, height: f64, screen: &Screen) {
        self.canvas = Canvas::new(width, height, screen.scale);
        let free = screen.free;
        let above = (ABOVE_THE_EDGE * screen.scale).round() as i32;
        self.corner = POINT {
            x: free.left + (free.right - free.left - self.canvas.width as i32) / 2,
            y: free.bottom - above - self.canvas.height as i32,
        };
    }

    /// Gives the picture to Windows.
    fn update(&self) -> windows::core::Result<()> {
        let bitmap = Bitmap::new(self.canvas.width, self.canvas.height)?;
        // SAFETY: the bitmap has as many dots as the canvas, and nothing else uses them now.
        unsafe {
            bitmap
                .dots
                .copy_from_nonoverlapping(self.canvas.dots.as_ptr(), self.canvas.dots.len());
        }
        let size = SIZE {
            cx: self.canvas.width as i32,
            cy: self.canvas.height as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: a window of this thread, and pointers that are valid during the call.
        unsafe {
            UpdateLayeredWindow(
                self.window,
                None,
                Some(&self.corner),
                Some(&size),
                Some(bitmap.context),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }

    fn bring_to_front(&self) -> windows::core::Result<()> {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        // SAFETY: a window of this thread.
        unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) }
    }
}

fn draw_picture(canvas: &mut Canvas, picture: &Picture) {
    let middle = (WIDTH + LONGER) / 2.0;
    let left = middle - WIDTH / 2.0;
    for dot in picture.dots.iter().filter(|dot| dot.alpha > 0.02) {
        let square = Rect {
            x: left + dot.x - dot.radius,
            y: dot.y - dot.radius,
            width: 2.0 * dot.radius,
            height: 2.0 * dot.radius,
        };
        canvas.fill(square, dot.radius, color(dot.ink, dot.alpha));
    }
    if let Some(height) = picture.cursor {
        let bar = Rect {
            x: middle - 1.1,
            y: (HEIGHT - height) / 2.0,
            width: 2.2,
            height,
        };
        canvas.fill(bar, 1.1, color(Ink::Clay, 1.0));
    }
}

/// The colors of the app: clay is live, moss is finished.
fn color(ink: Ink, alpha: f64) -> Color {
    let ink = match ink {
        Ink::Paper => [247.0, 243.0, 237.0],
        Ink::Moss => [143.0, 184.0, 168.0],
        Ink::Clay => [207.0, 125.0, 76.0],
    };
    Color(ink, alpha)
}

/// The screen with the window that has the keyboard.
struct Screen {
    /// Without the taskbar.
    free: RECT,
    scale: f64,
}

impl Screen {
    fn with_keyboard() -> Self {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut across, mut down) = (0, 0);
        // SAFETY: only reads. There always is a first screen.
        unsafe {
            let screen = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let _ = GetMonitorInfoW(screen, &mut info);
            let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut across, &mut down);
        }
        let scale = match across {
            0 => 1.0,
            dots => f64::from(dots) / NATURAL,
        };
        Self {
            free: info.rcWork,
            scale,
        }
    }
}

/// A picture that Windows can draw into and show.
struct Bitmap {
    context: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    dots: *mut [u8; 4],
}

impl Bitmap {
    fn new(width: usize, height: usize) -> windows::core::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // The first row is the upper one.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut dots = std::ptr::null_mut();
        // SAFETY: Windows makes the bitmap and says where its dots are. `Drop` gives both back.
        unsafe {
            let context = CreateCompatibleDC(None);
            let made = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut dots, None, 0);
            let bitmap = made.inspect_err(|_| _ = DeleteDC(context))?;
            Ok(Self {
                context,
                bitmap,
                before: SelectObject(context, bitmap.into()),
                dots: dots.cast(),
            })
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and nobody uses them after this.
        unsafe {
            SelectObject(self.context, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.context);
        }
    }
}

/// Lets Windows write a text in the font of its own windows.
fn text_mask(text: &str, size: f64, width: f64, scale: f64) -> windows::core::Result<Mask> {
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
        ..Default::default()
    };
    let mut letters = HSTRING::from(text).to_vec();
    let mut area = RECT {
        right: (width * scale) as i32,
        ..Default::default()
    };
    let style = DT_WORDBREAK | DT_NOPREFIX;
    // SAFETY: the pointers are valid during the calls, and the font is given back after its last use.
    unsafe {
        let value = Some((&raw mut metrics).cast());
        let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
        SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.cbSize, value, flags)?;
        let mut font = metrics.lfMessageFont;
        // Below zero it is the size of the letters, without the room around them.
        font.lfHeight = -(size * scale).round() as i32;
        // The colored edges of the other kind need to know what is below.
        font.lfQuality = ANTIALIASED_QUALITY;
        let font = CreateFontIndirectW(&font);
        let measure = Bitmap::new(1, 1)?;
        let before = SelectObject(measure.context, font.into());
        DrawTextW(
            measure.context,
            &mut letters,
            &mut area,
            style | DT_CALCRECT,
        );
        SelectObject(measure.context, before);
        let (width, height) = (area.right.max(1) as usize, area.bottom.max(1) as usize);

        let picture = Bitmap::new(width, height)?;
        let before = SelectObject(picture.context, font.into());
        SetBkMode(picture.context, TRANSPARENT);
        SetTextColor(picture.context, COLORREF(0x00FF_FFFF));
        DrawTextW(picture.context, &mut letters, &mut area, style);
        let _ = GdiFlush();
        let dots = std::slice::from_raw_parts(picture.dots, width * height);
        // White on black, so that each color says how much is covered.
        let dots = dots.iter().map(|[_, green, ..]| *green).collect();
        SelectObject(picture.context, before);
        let _ = DeleteObject(font.into());
        Ok(Mask {
            width,
            height,
            dots,
        })
    }
}
