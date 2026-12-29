//! Put text at the cursor of the app in front: clipboard, Ctrl+V, clipboard back (ADR-0065, ADR-0093).
//! Windows asks for no permission, but it lets no app type into one that runs as administrator.

use std::mem::size_of;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tauri::AppHandle;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GlobalFree, ERROR_ACCESS_DENIED, HANDLE, HGLOBAL, HWND,
};
use windows::Win32::Graphics::Gdi::{
    DeleteEnhMetaFile, GetEnhMetaFileBits, SetEnhMetaFileBits, HENHMETAFILE,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_ENHMETAFILE, CF_METAFILEPICT, CF_OWNERDISPLAY, CF_PALETTE, CF_UNICODETEXT,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId,
    HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};

use super::away::is_locked;
use super::password::is_password_field_after_text;

/// The app in front reads the clipboard after it gets Ctrl+V. Nothing tells us when it is done.
const READ_TIME: Duration = Duration::from_millis(500);
/// Another program may have the clipboard open for a moment.
const CLIPBOARD_BUSY: Duration = Duration::from_secs(2);

/// Clipboard managers skip contents with this. Password managers mark a password with it.
const NOT_FOR_MONITORS: PCWSTR = w!("ExcludeClipboardContentFromMonitorProcessing");
/// An older mark with the same meaning.
const NOT_FOR_VIEWERS: PCWSTR = w!("Clipboard Viewer Ignore");
/// With the number 0, the clipboard history of Windows (Win+V) leaves it out.
const IN_HISTORY: PCWSTR = w!("CanIncludeInClipboardHistory");
/// With the number 0, it stays on this PC.
const IN_CLOUD: PCWSTR = w!("CanUploadToCloudClipboard");

/// Data that means something only while its app has the clipboard, or that is no plain block of memory.
/// Put back, it would be broken, and the other forms of the same contents serve better.
const TIED_TO_THEIR_APP: [&str; 13] = [
    "DataObject",
    "Ole Private Data",
    "Object Descriptor",
    "Link Source",
    "Link Source Descriptor",
    "ObjectLink",
    "OwnerLink",
    "Native",
    "Embed Source",
    "Embedded Object",
    // Files that lie nowhere yet, such as an attachment of a mail.
    "FileContents",
    "FileGroupDescriptor",
    "FileGroupDescriptorW",
];

/// Windows asks for no permission to type into other apps.
pub(super) fn allowed() -> bool {
    true
}

pub(super) fn ask_for_access() {}

pub(super) fn allowed_by_hand() -> bool {
    false
}

/// The process ID of the app in front.
pub(super) fn app_in_front(_app: &AppHandle) -> Option<i32> {
    front_pid()
}

pub(super) fn front_pid() -> Option<i32> {
    // SAFETY: only reads. A window that is gone has no process.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        // Apps from the Store show their window inside of one that belongs to Windows.
        let inside = FindWindowExW(Some(window), None, w!("Windows.UI.Core.CoreWindow"), None);
        let mut pid = 0;
        GetWindowThreadProcessId(inside.unwrap_or(window), Some(&mut pid));
        (pid != 0).then_some(pid as i32)
    }
}

/// Closes the handle in the end.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle is ours, and nobody uses it after this.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn process(pid: i32) -> windows::core::Result<Owned> {
    // SAFETY: the caller of `OpenProcess` owns the handle.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) }.map(Owned)
}

/// Whether this app runs as administrator and mojiroku does not. Windows then drops the Ctrl+V and
/// reports no error.
pub(super) fn is_above_us(pid: i32) -> bool {
    // SAFETY: a constant that stands for this process.
    let us = unsafe { GetCurrentProcess() };
    let is_above = match process(pid) {
        Ok(app) => is_elevated(app.0),
        // It runs as another user, who is an administrator.
        Err(error) => is_denied(&error),
    };
    is_above && !is_elevated(us)
}

fn is_denied(error: &windows::core::Error) -> bool {
    error.code() == ERROR_ACCESS_DENIED.to_hresult()
}

fn is_elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    // SAFETY: `process` is a valid handle, and the token is ours if there is no error.
    if let Err(error) = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } {
        // The token of an administrator is closed to us.
        return is_denied(&error);
    }
    let token = Owned(token);
    let mut elevation = TOKEN_ELEVATION::default();
    let size = size_of::<TOKEN_ELEVATION>() as u32;
    // SAFETY: `elevation` has the size that is named.
    let read = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size,
            &mut 0,
        )
    };
    read.is_ok() && elevation.TokenIsElevated != 0
}

/// The name of an app as the user knows it.
pub(super) fn app_name(pid: i32) -> Option<String> {
    let app = process(pid).ok()?;
    let mut path = [0_u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: `path` has the room that `length` names.
    unsafe {
        let path = PWSTR(path.as_mut_ptr());
        QueryFullProcessImageNameW(app.0, PROCESS_NAME_WIN32, path, &mut length).ok()?;
    }
    let file = String::from_utf16_lossy(&path[..length as usize]);
    description(&path).or_else(|| Some(Path::new(&file).file_stem()?.to_str()?.to_owned()))
}

/// What a program says about itself, such as "Google Chrome" for `chrome.exe`.
fn description(path: &[u16]) -> Option<String> {
    let path = PCWSTR(path.as_ptr());
    // SAFETY: `path` ends with a NUL. The two values lie inside of `info`, which outlives them, and
    // Windows says how long they are.
    unsafe {
        let mut info = vec![0_u8; GetFileVersionInfoSizeW(path, None) as usize];
        GetFileVersionInfoW(path, None, info.len() as u32, info.as_mut_ptr().cast()).ok()?;
        let value = |name: &str| {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            let name = PCWSTR(name.as_ptr());
            let found = VerQueryValueW(info.as_ptr().cast(), name, &mut start, &mut length);
            (found.as_bool() && length > 0).then_some((start.cast::<u16>(), length as usize))
        };
        let (language, _) = value(r"\VarFileInfo\Translation")?;
        let (language, code_page) = (language.read_unaligned(), language.add(1).read_unaligned());
        let (text, length) = value(&format!(
            r"\StringFileInfo\{language:04x}{code_page:04x}\FileDescription"
        ))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        let text = text.trim_matches(['\0', ' ']);
        (!text.is_empty()).then(|| text.to_owned())
    }
}

/// Puts the clipboard back after the last text.
static CLEANUP: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// What became of a text.
pub(super) struct Pasted {
    pub is_typed: bool,
    /// Whether it is on the clipboard instead. Another program may keep the clipboard to itself.
    pub is_copied: bool,
    /// Whether the user was in a password field at that moment. Also `true` if nobody knows, because
    /// the app in front does not answer.
    pub in_password_field: bool,
}

/// Pastes `text` if `target` is still in front. The old clipboard comes back a moment later. Otherwise
/// leaves `text` on the clipboard.
pub(super) fn paste(_app: &AppHandle, text: String, target: Option<i32>) -> Pasted {
    paste_into(&text, target)
}

pub(super) fn paste_into(text: &str, target: Option<i32>) -> Pasted {
    let mut cleanup = CLEANUP.lock().unwrap_or_else(PoisonError::into_inner);
    // Or this one would take the last text for the clipboard of the user.
    if let Some(last) = cleanup.take() {
        let _ = last.join();
    }
    let is_there = || target.is_some() && front_pid() == target && !is_locked();
    let old = (is_there() && !target.is_some_and(is_above_us))
        .then(|| exchange_for_text(text))
        .flatten();
    // Reading a large clipboard is long enough to get into another app.
    let is_typed = old.is_some() && is_there() && press_control_v();
    // Offer the text as an ordinary copy.
    let is_copied = !is_typed && write_text(text);
    if let Some((old, change)) = old.filter(|_| is_typed) {
        *cleanup = Some(std::thread::spawn(move || {
            std::thread::sleep(READ_TIME);
            put_back(old, change);
        }));
    }
    // Only now: the wait for the last clipboard is long enough to get into another field, and the answer
    // may take a moment.
    let in_password_field = is_password_field_after_text();
    Pasted {
        is_typed,
        is_copied,
        in_password_field,
    }
}

/// A form of the contents of the clipboard, such as plain or styled text, and its bytes.
type Form = (u32, Vec<u8>);

/// The clipboard while it is open. No other program can use it until this is dropped.
struct Clipboard {
    /// Who has the clipboard. Without a window, Windows would take nothing.
    owner: HWND,
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: this thread opened it and made the window.
        unsafe {
            let _ = CloseClipboard();
            let _ = DestroyWindow(self.owner);
        }
    }
}

impl Clipboard {
    fn open() -> Option<Self> {
        // SAFETY: a window that is never shown, of a class from Windows.
        let owner = unsafe {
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
            )
        };
        let owner = owner.ok()?;
        let started = Instant::now();
        // SAFETY: `owner` is a window of this thread.
        while let Err(error) = unsafe { OpenClipboard(Some(owner)) } {
            if started.elapsed() > CLIPBOARD_BUSY {
                eprintln!("dictation clipboard: {error}");
                // SAFETY: as above.
                let _ = unsafe { DestroyWindow(owner) };
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Some(Self { owner })
    }

    fn read(&self) -> Vec<Form> {
        let mut forms = Vec::new();
        let mut format = 0;
        loop {
            // SAFETY: the clipboard is open. 0 starts from the beginning and also is the end.
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                return forms;
            }
            if can_be_copied(format) {
                // The marks of a password count by being there, with or without data.
                let bytes = self.bytes(format);
                let bytes = bytes.or_else(|| is_mark(format).then(Vec::new));
                forms.extend(bytes.map(|bytes| (format, bytes)));
            }
        }
    }

    fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open and keeps the memory. `can_be_copied` leaves out what is no block
        // of memory, and Windows says how long a block is.
        unsafe {
            let data = GetClipboardData(format).ok()?;
            if format == DRAWING {
                let drawing = HENHMETAFILE(data.0);
                let mut bytes = vec![0; GetEnhMetaFileBits(drawing, None) as usize];
                let length = GetEnhMetaFileBits(drawing, Some(&mut bytes)) as usize;
                return (length > 0).then_some(bytes);
            }
            let memory = HGLOBAL(data.0);
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(start, GlobalSize(memory)).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        }
    }

    fn write(&self, forms: &[Form]) -> bool {
        // SAFETY: the clipboard is open, and the window of this thread owns it from here on.
        let is_empty = unsafe { EmptyClipboard() }.is_ok();
        is_empty
            && forms
                .iter()
                .fold(true, |all, (format, bytes)| add(*format, bytes) && all)
    }
}

/// The one kind of drawing that can be turned into bytes and back.
const DRAWING: u32 = CF_ENHMETAFILE.0 as u32;

/// Adds a form to the open clipboard.
fn add(format: u32, bytes: &[u8]) -> bool {
    if format == DRAWING {
        // SAFETY: the clipboard owns the drawing once it has taken it.
        return unsafe {
            let drawing = SetEnhMetaFileBits(bytes);
            let is_taken = SetClipboardData(format, Some(HANDLE(drawing.0))).is_ok();
            is_taken || {
                let _ = DeleteEnhMetaFile(Some(drawing));
                false
            }
        };
    }
    // SAFETY: the memory has room for the bytes. The clipboard owns it once it has taken it.
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else {
            return false;
        };
        let start = GlobalLock(memory).cast::<u8>();
        if !start.is_null() {
            start.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(memory);
            if SetClipboardData(format, Some(HANDLE(memory.0))).is_ok() {
                return true;
            }
        }
        let _ = GlobalFree(Some(memory));
        false
    }
}

fn can_be_copied(format: u32) -> bool {
    // These hold a drawing object. Windows makes them again from their other forms.
    let drawings = [CF_BITMAP, CF_METAFILEPICT, CF_PALETTE];
    // What an app draws itself, and what only it understands.
    let private = u32::from(CF_OWNERDISPLAY.0)..=0x8E;
    let private_too = 0x200..=0x3FF;
    !drawings.iter().any(|kind| u32::from(kind.0) == format)
        && !private.contains(&format)
        && !private_too.contains(&format)
        && !name(format).is_some_and(|name| TIED_TO_THEIR_APP.contains(&name.as_str()))
}

/// The name of a format that is not one of Windows itself.
fn name(format: u32) -> Option<String> {
    let mut name = [0_u16; 128];
    // SAFETY: only writes into `name`.
    let length = unsafe { GetClipboardFormatNameW(format, &mut name) };
    (length > 0).then(|| String::from_utf16_lossy(&name[..length as usize]))
}

fn format(name: PCWSTR) -> u32 {
    // SAFETY: a constant name that ends with a NUL. The same name always has the same number.
    unsafe { RegisterClipboardFormatW(name) }
}

fn plain_text(text: &str) -> Form {
    // Apps for Windows expect both signs at the end of a line.
    let lines = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let bytes = lines.encode_utf16().chain([0]).flat_map(u16::to_ne_bytes);
    (u32::from(CF_UNICODETEXT.0), bytes.collect())
}

/// The number 0 as a form of the clipboard.
const NO: [u8; 4] = [0; 4];

/// Puts `text` on the clipboard for a moment. Returns what was there before, and the number of this
/// change.
fn exchange_for_text(text: &str) -> Option<(Vec<Form>, u32)> {
    let clipboard = Clipboard::open()?;
    let old = clipboard.read();
    let is_written = clipboard.write(&[
        plain_text(text),
        (format(NOT_FOR_MONITORS), NO.to_vec()),
        (format(IN_HISTORY), NO.to_vec()),
        (format(IN_CLOUD), NO.to_vec()),
    ]);
    drop(clipboard);
    // SAFETY: only reads. Windows counts once more when the clipboard is closed.
    let change = unsafe { GetClipboardSequenceNumber() };
    if !is_written {
        put_back(old, change);
        return None;
    }
    Some((old, change))
}

/// The text as if the user had copied it, but only on this PC.
pub(super) fn write_text(text: &str) -> bool {
    let forms = [plain_text(text), (format(IN_CLOUD), NO.to_vec())];
    Clipboard::open().is_some_and(|clipboard| clipboard.write(&forms))
}

fn put_back(old: Vec<Form>, change: u32) {
    let Some(clipboard) = Clipboard::open() else {
        return;
    };
    // SAFETY: only reads.
    let is_ours = unsafe { GetClipboardSequenceNumber() } == change;
    // Leave it alone if something was copied in the meantime.
    if is_ours {
        // Put back, a password would stay there for good. Its password manager clears it only if nobody
        // else wrote since then.
        clipboard.write(if is_secret(&old) { &[] } else { &old });
    }
}

fn is_mark(kind: u32) -> bool {
    kind == format(NOT_FOR_MONITORS) || kind == format(NOT_FOR_VIEWERS)
}

fn is_secret(forms: &[Form]) -> bool {
    let history = format(IN_HISTORY);
    forms.iter().any(|(format, bytes)| {
        is_mark(*format) || *format == history && bytes.iter().all(|&byte| byte == 0)
    })
}

/// No key has this number, so that pressing it does nothing. Windows still takes it for a key.
pub(super) const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Keeps Alt or the Windows key from opening a menu when it goes up.
pub(super) fn press_nothing() {
    send(&[press(NOTHING), release(NOTHING)]);
}

fn press_control_v() -> bool {
    let held: Vec<_> = [
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
        VK_LCONTROL,
        VK_RCONTROL,
    ]
    .into_iter()
    // SAFETY: only reads. The sign says that the key is down now.
    .filter(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
    .collect();
    // Between two of these the menus stay closed.
    let nothing = [press(NOTHING), release(NOTHING)];
    let mut inputs = Vec::new();
    // The user may hold a key of a shortcut, or the one of the next dictation. Ctrl+Shift+V is something
    // else, so it goes up and down again.
    if !held.is_empty() {
        inputs.extend(nothing);
        inputs.extend(held.iter().copied().map(release));
    }
    inputs.extend([
        press(VK_LCONTROL),
        press(VK_V),
        release(VK_V),
        release(VK_LCONTROL),
    ]);
    if !held.is_empty() {
        inputs.extend(held.into_iter().map(press));
        inputs.extend(nothing);
    }
    for input in &mut inputs {
        input.Anonymous.ki.dwExtraInfo = OURS;
    }
    send(&inputs)
}

/// Marks the keys of a paste, so that the watcher does not take them for the user's. Any number that no
/// other program uses will do.
pub(super) const OURS: usize = 0x6D6A_726B;

pub(super) fn press(key: VIRTUAL_KEY) -> INPUT {
    let is_far = [VK_RMENU, VK_RCONTROL, VK_LWIN, VK_RWIN].contains(&key);
    // SAFETY: only reads the table of the keyboard.
    let place = unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: place as u16,
                dwFlags: match is_far {
                    true => KEYEVENTF_EXTENDEDKEY,
                    false => KEYBD_EVENT_FLAGS(0),
                },
                ..Default::default()
            },
        },
    }
}

pub(super) fn release(key: VIRTUAL_KEY) -> INPUT {
    let mut input = press(key);
    // SAFETY: `press` filled this part.
    unsafe { input.Anonymous.ki.dwFlags |= KEYEVENTF_KEYUP };
    input
}

pub(super) fn send(inputs: &[INPUT]) -> bool {
    // SAFETY: valid entries and the size of one.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}
