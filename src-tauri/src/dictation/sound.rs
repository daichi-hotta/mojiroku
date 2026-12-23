//! A pen touches the paper when dictation starts to listen, and leaves it when it stops. The sounds are
//! our own (`design/sounds/dictation.py`).

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::NSSound;
use objc2_foundation::NSData;
use tauri::AppHandle;

const START: &[u8] = include_bytes!("../../sounds/dictation-start.wav");
const END: &[u8] = include_bytes!("../../sounds/dictation-end.wav");

thread_local! {
    /// Only on the main thread. A sound stops when nobody holds it any more.
    static PLAYING: RefCell<Option<Retained<NSSound>>> = const { RefCell::new(None) };
}

/// The pen on the paper. It leaves it when this is dropped, so that no start stays without its end.
pub(super) struct Pen<'a>(&'a AppHandle);

impl<'a> Pen<'a> {
    pub(super) fn down(app: &'a AppHandle) -> Self {
        play(app, START);
        Self(app)
    }
}

impl Drop for Pen<'_> {
    fn drop(&mut self) {
        play(self.0, END);
    }
}

fn play(app: &AppHandle, sound: &'static [u8]) {
    let _ = app.run_on_main_thread(move || {
        let data = NSData::with_bytes(sound);
        let sound = NSSound::initWithData(NSSound::alloc(), &data);
        if let Some(sound) = &sound {
            sound.play();
        }
        PLAYING.set(sound);
    });
}
