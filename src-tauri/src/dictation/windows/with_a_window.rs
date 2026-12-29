//! Tries the keys, the clipboard, the password fields and the display with a real window. It takes the
//! keyboard and the clipboard of the PC for a few seconds.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SetFocus, VIRTUAL_KEY, VK_C, VK_LSHIFT, VK_RCONTROL, VK_RMENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, FindWindowW, GetForegroundWindow, IsWindowVisible,
    PeekMessageW, SendMessageW, SetForegroundWindow, TranslateMessage, ES_PASSWORD, MSG, PM_REMOVE,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_GETTEXT, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

use super::display::Frame;
use super::held_key::{follow_in_all_apps, used_in_shortcut, Change, HeldKey};
use super::panel;
use super::password::{get_ready, is_password_field};
use super::paste::{front_pid, paste_into, press, press_nothing, release, send, write_text};

/// Lets Windows deliver what came for the windows of this thread.
fn wait(milliseconds: u64) {
    let until = Instant::now() + Duration::from_millis(milliseconds);
    let mut message = MSG::default();
    while Instant::now() < until {
        // SAFETY: `message` is valid during the calls.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs `work` on another thread, as the app does, because the window has to answer meanwhile.
fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let thread = std::thread::spawn(work);
    while !thread.is_finished() {
        wait(10);
    }
    thread.join().unwrap()
}

fn window(class: PCWSTR, style: WINDOW_STYLE, inside: Option<HWND>) -> HWND {
    let (title, size) = match inside {
        Some(_) => (w!(""), 200),
        None => (w!("mojiroku test"), 400),
    };
    let no_style = WINDOW_EX_STYLE(0);
    // SAFETY: classes of Windows, and `inside` is a window of this thread.
    unsafe {
        CreateWindowExW(
            no_style,
            class,
            title,
            style | WS_VISIBLE,
            0,
            0,
            size,
            size,
            inside,
            None,
            None,
            None,
        )
    }
    .unwrap()
}

fn text(field: HWND) -> String {
    let mut text = [0_u16; 100];
    let (room, start) = (WPARAM(text.len()), LPARAM(text.as_mut_ptr() as isize));
    // SAFETY: `text` has the room that is named.
    let length = unsafe { SendMessageW(field, WM_GETTEXT, Some(room), Some(start)) };
    String::from_utf16_lossy(&text[..length.0 as usize])
}

fn focus(field: HWND) {
    // SAFETY: a window of this thread.
    unsafe { SetFocus(Some(field)) }.unwrap();
    wait(100);
}

fn tap_while(held: VIRTUAL_KEY, tapped: Option<VIRTUAL_KEY>) {
    send(&[press(held)]);
    wait(50);
    if let Some(key) = tapped {
        send(&[press(key), release(key)]);
        wait(50);
    }
    // Longer than the thread waits before it looks whether the key is still down.
    wait(200);
    send(&[release(held)]);
    wait(100);
}

#[test]
fn it_follows_a_key_and_types_into_a_window() {
    let top = window(w!("STATIC"), WS_OVERLAPPEDWINDOW, None);
    let password = window(
        w!("EDIT"),
        WS_CHILD | WINDOW_STYLE(ES_PASSWORD as u32),
        Some(top),
    );
    let field = window(w!("EDIT"), WS_CHILD, Some(top));
    // Windows gives the front only to a program that had the last input.
    press_nothing();
    // SAFETY: a window of this thread.
    let _ = unsafe { SetForegroundWindow(top) };
    focus(field);
    let us = front_pid();
    assert_eq!(us, Some(std::process::id() as i32), "not in front");

    // The run takes long on the machine of the CI, so it goes on and names all that is wrong in the end.
    let mut wrong = Vec::new();
    let mut check = |is_right: bool, what: &str| {
        if !is_right {
            wrong.push(what.to_owned());
        }
    };

    get_ready();
    wait(3000);
    let asked = Instant::now();
    let is_password = aside(is_password_field);
    println!("the password check took {:?}", asked.elapsed());
    check(!is_password, "an empty field counts as a password");

    // The clipboard of the user comes back, and nothing of a key is left.
    write_text("昨日");
    let pasted = aside(move || paste_into("こんにちは。", us));
    check(pasted.is_typed, "the first text is not typed");
    check(
        !pasted.in_password_field,
        "the first text counts as a password",
    );
    wait(700);
    check(
        text(field) == "こんにちは。",
        &format!("typed: {}", text(field)),
    );
    let pasted = aside(|| paste_into("明日", Some(-1)));
    check(
        !pasted.is_typed && pasted.is_copied,
        "a text for another app is not on the clipboard",
    );
    // Now it is the clipboard of the user.
    let pasted = aside(move || paste_into("!", us));
    check(pasted.is_typed, "the second text is not typed");
    wait(700);
    let v = VIRTUAL_KEY(u16::from(b'V'));
    send(&[
        press(VK_RCONTROL),
        press(v),
        release(v),
        release(VK_RCONTROL),
    ]);
    wait(200);
    check(
        text(field) == "こんにちは。!明日",
        &format!("after Ctrl+V: {}", text(field)),
    );

    // Shift stays down for the user, and Ctrl+Shift+V would do nothing here.
    send(&[press(VK_LSHIFT)]);
    let pasted = aside(move || paste_into("?", us));
    check(pasted.is_typed, "nothing is typed while Shift is down");
    // SAFETY: only reads.
    let is_down = unsafe { GetAsyncKeyState(i32::from(VK_LSHIFT.0)) } < 0;
    send(&[release(VK_LSHIFT)]);
    wait(700);
    check(is_down, "the paste let go of Shift");
    check(
        text(field) == "こんにちは。!明日?",
        &format!("with Shift: {}", text(field)),
    );

    focus(password);
    check(aside(is_password_field), "a password field is not seen");
    focus(field);
    check(!aside(is_password_field), "a field counts as a password");

    let (sender, changes) = mpsc::channel();
    for (key, held) in [
        (VK_RCONTROL, HeldKey::RightControl),
        (VK_RMENU, HeldKey::RightAlt),
    ] {
        let sender = sender.clone();
        follow_in_all_apps(held, move |change, at| _ = sender.send((change, at)));
        wait(200);
        for tapped in [None, Some(VK_C)] {
            tap_while(key, tapped);
            let changes: Vec<_> = changes.try_iter().collect();
            let [(Change::Pressed, down), (Change::Released, up)] = changes[..] else {
                check(false, &format!("{held:?} with {tapped:?}: {changes:?}"));
                continue;
            };
            let what = format!("{held:?} with {tapped:?} for {:?}", up - down);
            check(up - down > Duration::from_millis(200), &what);
            let is_shortcut = used_in_shortcut(down, up);
            check(
                is_shortcut == tapped.is_some(),
                &format!("{what}, shortcut: {is_shortcut}"),
            );
        }
        // The text of one dictation comes while the user already holds the key for the next.
        send(&[press(key)]);
        wait(50);
        let pasted = aside(move || paste_into("", us));
        check(pasted.is_typed, "nothing is typed while the key is down");
        wait(200);
        send(&[release(key)]);
        wait(100);
        let changes: Vec<_> = changes.try_iter().collect();
        let [(Change::Pressed, down), (Change::Released, up)] = changes[..] else {
            check(false, &format!("{held:?} during a paste: {changes:?}"));
            continue;
        };
        let what = format!("{held:?} during a paste for {:?}", up - down);
        check(up - down > Duration::from_millis(200), &what);
        check(
            !used_in_shortcut(down, up),
            &format!("{what} is a shortcut"),
        );
    }

    // SAFETY: only reads.
    let front = unsafe { GetForegroundWindow() };
    panel::draw(Some(Frame::Message("声を聞き取れませんでした。")));
    wait(100);
    // SAFETY: only reads.
    unsafe {
        let display = FindWindowW(w!("mojiroku dictation"), None).unwrap_or_default();
        let is_shown = IsWindowVisible(display).as_bool();
        check(is_shown, "the display is not shown");
        let is_front = GetForegroundWindow() == front;
        check(is_front, "the display took the keyboard");
        panel::draw(None);
        let is_gone = !IsWindowVisible(display).as_bool();
        check(is_gone, "the display stays");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
