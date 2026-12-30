//! One key held alone, such as the right Ctrl key. The global shortcuts of Windows need a second key, so
//! this follows the keyboard in all apps through Raw Input. That only tells us of a key, so typing never
//! waits for mojiroku. Of the other keys and the mouse buttons it only notes when the last one went down,
//! never which one it was.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tauri::AppHandle;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetMessageW, KillTimer, PostThreadMessageW, SetTimer,
    HWND_MESSAGE, MSG, RI_KEY_BREAK, RI_KEY_E0, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_INPUT,
    WM_TIMER,
};

use super::paste::{press_nothing, NOTHING, OURS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeldKey {
    RightControl,
    RightAlt,
}

impl HeldKey {
    /// The names of the browser for the keys.
    pub(super) fn parse(shortcut: &str) -> Option<Self> {
        match shortcut {
            "ControlRight" => Some(Self::RightControl),
            "AltRight" => Some(Self::RightAlt),
            _ => None,
        }
    }

    /// Whether so many shortcuts have it that nothing may appear before it is clear that this is none.
    /// Some people copy with the right Ctrl key, and the right Alt key types € and @ on many keyboards.
    pub(super) fn is_in_shortcuts(self) -> bool {
        true
    }

    fn key(self) -> VIRTUAL_KEY {
        match self {
            Self::RightControl => VK_RCONTROL,
            Self::RightAlt => VK_RMENU,
        }
    }

    /// Raw Input names a pair of keys once and says apart from that which one it is.
    fn is(self, key: VIRTUAL_KEY, is_right: bool) -> bool {
        let pair = match self {
            Self::RightControl => VK_CONTROL,
            Self::RightAlt => VK_MENU,
        };
        key == pair && is_right
    }

    /// Where the right Alt key is AltGr, Windows presses the left Ctrl key along with it.
    fn comes_with(self, key: VIRTUAL_KEY, is_right: bool) -> bool {
        self == Self::RightAlt && key == VK_CONTROL && !is_right
    }

    /// Whether another key of this kind is down already.
    fn has_company(self) -> bool {
        [
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
        ]
        .into_iter()
        .filter(|&key| key != self.key())
        .filter(|&key| !(self == Self::RightAlt && key == VK_LCONTROL))
        .any(is_down)
    }
}

/// Another key this soon means a shortcut such as Ctrl+C. Later it is a slip, and the text that was
/// already spoken must not get lost.
pub(super) const SHORTCUT: Duration = Duration::from_secs(1);

/// When another key or a mouse button went down last.
static LAST_OTHER: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether a key or the mouse was pressed while the key was down.
pub(super) fn used_in_shortcut(down: Instant, up: Instant) -> bool {
    let last = LAST_OTHER.lock().unwrap_or_else(PoisonError::into_inner);
    last.is_some_and(|last| (down..up).contains(&last))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Pressed,
    Released,
    /// Only macOS reports this. Here `used_in_shortcut` knows of the modifiers too.
    #[allow(dead_code)]
    Shortcut,
}

/// What the key does. Windows repeats the press while it is down.
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Up,
    Held,
    /// It went down with others, as in Shift+Ctrl.
    InShortcut,
}

impl State {
    fn next(self, is_down: bool, has_company: bool) -> (Self, Option<Change>) {
        match (self, is_down) {
            (Self::Up, true) if has_company => (Self::InShortcut, None),
            (Self::Up, true) => (Self::Held, Some(Change::Pressed)),
            (Self::Held, false) => (Self::Up, Some(Change::Released)),
            (Self::InShortcut, false) => (Self::Up, None),
            _ => (self, None),
        }
    }
}

type Changed = Arc<dyn Fn(Change, Instant) + Send + Sync>;

/// The key to follow, and whom to tell.
static WATCHED: Mutex<Option<(HeldKey, Changed)>> = Mutex::new(None);
/// The thread that follows it, once there is one. It stays until the app ends.
static THREAD: AtomicU32 = AtomicU32::new(0);
/// Windows gave us no window or no input, so the key does nothing.
static FAILED: AtomicBool = AtomicBool::new(false);
/// Tells the thread to look at `WATCHED` again.
const LOOK_AGAIN: u32 = WM_APP;

/// How often to look whether a key that went down is still down. Windows does not report the release
/// when it asks for the administrator or locks the screen meanwhile.
const STILL_DOWN: u32 = 100;

fn watched() -> Option<(HeldKey, Changed)> {
    let watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    watched.clone()
}

fn set_watched(watched: Option<(HeldKey, Changed)>) {
    *WATCHED.lock().unwrap_or_else(PoisonError::into_inner) = watched;
}

/// Calls `changed` with the time of the change, on a thread of its own.
pub(super) fn watch(
    _app: &AppHandle,
    key: HeldKey,
    changed: impl Fn(Change, Instant) + Send + Sync + 'static,
) {
    follow_in_all_apps(key, changed);
}

pub(super) fn follow_in_all_apps(
    key: HeldKey,
    changed: impl Fn(Change, Instant) + Send + Sync + 'static,
) {
    set_watched(Some((key, Arc::new(changed))));
    if THREAD.load(Ordering::SeqCst) == 0 {
        let (ready, is_ready) = mpsc::channel();
        std::thread::spawn(move || {
            if let Err(error) = follow_keyboard(&ready) {
                eprintln!("dictation key: {error}");
            }
        });
        // Until it can be told of a change.
        match is_ready.recv() {
            Ok(id) => THREAD.store(id, Ordering::SeqCst),
            Err(_) => FAILED.store(true, Ordering::SeqCst),
        }
    }
    look_again();
}

/// Whether the key can work. The settings screen says if not.
pub(super) fn can_be_followed() -> bool {
    !FAILED.load(Ordering::SeqCst)
}

pub(super) fn stop_watching(_app: &AppHandle) {
    set_watched(None);
    look_again();
}

fn look_again() {
    let thread = THREAD.load(Ordering::SeqCst);
    if thread != 0 {
        // SAFETY: a message without pointers.
        let _ = unsafe { PostThreadMessageW(thread, LOOK_AGAIN, WPARAM(0), LPARAM(0)) };
    }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: only reads. The sign says that the key is down now.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// The numbers of the HID standard for keyboards and mice.
const KEYBOARD: u16 = 6;
const MOUSE: u16 = 2;

/// Asks for the input of all apps, or for no input any more.
fn listen_to(device: u16, window: Option<HWND>) -> windows::core::Result<()> {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: device,
        dwFlags: window.map_or(RIDEV_REMOVE, |_| RIDEV_INPUTSINK),
        hwndTarget: window.unwrap_or_default(),
    };
    // SAFETY: a valid entry and its size.
    unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }
}

/// The key, whether it is the right one of a pair, and whether it went down.
type Key = (VIRTUAL_KEY, bool, bool);

enum Input {
    Key(Key),
    MouseButton,
    /// The mouse only moved, a button went up, or mojiroku pastes.
    Nothing,
}

fn read(input: LPARAM) -> Input {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: `raw` has room for the input of keyboards and mice, and `size` says how much.
    let read = unsafe {
        GetRawInputData(
            HRAWINPUT(input.0 as *mut _),
            RID_INPUT,
            Some((&raw mut raw).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX {
        return Input::Nothing;
    }
    if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
        // SAFETY: the type says which part is filled.
        let key = unsafe { raw.data.keyboard };
        if key.ExtraInformation as usize == OURS {
            return Input::Nothing;
        }
        let flags = u32::from(key.Flags);
        let (is_right, went_down) = (flags & RI_KEY_E0 != 0, flags & RI_KEY_BREAK == 0);
        return Input::Key((VIRTUAL_KEY(key.VKey), is_right, went_down));
    }
    /// The bits for "went down" of the five buttons, and for the two wheels. Ctrl with the wheel zooms.
    const BUTTONS: u16 = 0x0D55;
    // SAFETY: as above.
    let buttons = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
    match raw.header.dwType == RIM_TYPEMOUSE.0 && buttons & BUTTONS != 0 {
        true => Input::MouseButton,
        false => Input::Nothing,
    }
}

/// Part of some keys, such as Print Screen. No key of its own.
const PART_OF_A_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xFF);

/// Runs until the app ends. `ready` gets the ID of this thread.
fn follow_keyboard(ready: &mpsc::Sender<u32>) -> windows::core::Result<()> {
    // SAFETY: a window without a parent that is never shown and only gets messages. A window of a class
    // from Windows needs no procedure of ours.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )?
    };
    // SAFETY: only reads.
    let _ = ready.send(unsafe { windows::Win32::System::Threading::GetCurrentThreadId() });
    let mut state = State::Up;
    let mut message = MSG::default();
    // SAFETY: `message` is valid during the call. The answer is 0 or -1 only when nothing comes any more.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        let now = Instant::now();
        match message.message {
            LOOK_AGAIN => {
                state = State::Up;
                let _ = listen_to(MOUSE, None);
                let is_watched = watched().is_some();
                let listens = listen_to(KEYBOARD, is_watched.then_some(window));
                if let Err(error) = &listens {
                    eprintln!("dictation key: {error}");
                }
                if is_watched {
                    FAILED.store(listens.is_err(), Ordering::SeqCst);
                }
            }
            WM_INPUT => match (watched(), read(message.lParam)) {
                (Some((held, changed)), Input::Key((key, is_right, went_down))) => {
                    if held.is(key, is_right) {
                        state = follow(window, held, &changed, state, went_down, now);
                    } else if went_down
                        && key != PART_OF_A_KEY
                        && key != NOTHING
                        && !held.comes_with(key, is_right)
                    {
                        note_other(now);
                    }
                }
                (_, Input::MouseButton) => note_other(now),
                _ => {}
            },
            WM_TIMER => {
                if let Some((held, changed)) = watched() {
                    if !is_down(held.key()) {
                        state = follow(window, held, &changed, state, false, now);
                    }
                }
            }
            _ => {}
        }
        // Windows cleans up after WM_INPUT here.
        // SAFETY: the message that `GetMessageW` wrote.
        unsafe { DispatchMessageW(&message) };
    }
    Ok(())
}

fn note_other(now: Instant) {
    *LAST_OTHER.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
}

/// The key itself went down or up.
fn follow(
    window: HWND,
    held: HeldKey,
    changed: &Changed,
    before: State,
    went_down: bool,
    now: Instant,
) -> State {
    const TIMER: usize = 1;
    let (state, change) = before.next(went_down, before == State::Up && held.has_company());
    if state == before {
        return state;
    }
    // The mouse matters only while the key is down. Its moves are many messages.
    let _ = listen_to(MOUSE, went_down.then_some(window));
    // SAFETY: a timer of our own window, which needs no function.
    unsafe {
        match went_down {
            true => _ = SetTimer(Some(window), TIMER, STILL_DOWN, None),
            false => _ = KillTimer(Some(window), TIMER),
        }
    }
    if change == Some(Change::Pressed) && held == HeldKey::RightAlt {
        // Alt alone opens the menu of the app in front when it goes up, and the text would go there.
        press_nothing();
    }
    if let Some(change) = change {
        changed(change, now);
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(inputs: &[(bool, bool)]) -> Vec<Option<Change>> {
        let mut state = State::Up;
        inputs
            .iter()
            .map(|&(is_down, has_company)| {
                let (next, change) = state.next(is_down, has_company);
                state = next;
                change
            })
            .collect()
    }

    #[test]
    fn a_held_key_starts_once_and_ends_once() {
        assert_eq!(
            changes(&[(true, false), (true, false), (false, false), (false, false)]),
            [Some(Change::Pressed), None, Some(Change::Released), None]
        );
    }

    #[test]
    fn a_key_that_joins_others_is_no_dictation() {
        // Shift goes up first, and Windows repeats the press of the key that is still down.
        assert_eq!(
            changes(&[(true, true), (true, false), (false, false), (true, false)]),
            [None, None, None, Some(Change::Pressed)]
        );
    }
}
