//! A pen touches the paper when dictation starts to listen, and leaves it when it stops. The sounds are
//! our own (`design/sounds/dictation.py`).

use tauri::AppHandle;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

static START: &[u8] = include_bytes!("../../../sounds/dictation-start.wav");
static END: &[u8] = include_bytes!("../../../sounds/dictation-end.wav");

/// The pen on the paper. It leaves it when this is dropped, so that no start stays without its end.
pub(super) struct Pen;

impl Pen {
    pub(super) fn down(_app: &AppHandle) -> Self {
        play(START);
        Self
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        play(END);
    }
}

fn play(sound: &'static [u8]) {
    // SAFETY: a whole WAV file, which stays in memory while Windows plays it.
    let _ = unsafe {
        PlaySoundW(
            PCWSTR(sound.as_ptr().cast()),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
}
