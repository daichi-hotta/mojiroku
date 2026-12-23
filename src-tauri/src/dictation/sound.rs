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

#[derive(Clone, Copy)]
pub(super) enum Sound {
    Start,
    End,
}

pub(super) fn play(app: &AppHandle, sound: Sound) {
    let _ = app.run_on_main_thread(move || {
        let data = NSData::with_bytes(match sound {
            Sound::Start => START,
            Sound::End => END,
        });
        let sound = NSSound::initWithData(NSSound::alloc(), &data);
        if let Some(sound) = &sound {
            sound.play();
        }
        PLAYING.set(sound);
    });
}
