//! Whether the user is still at the PC. A recording that goes on without a key must not outlive that.

use std::time::Duration;

use windows::core::PWSTR;
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW, WTS_CURRENT_SESSION,
    WTS_SESSIONSTATE_LOCK,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;

/// The two clocks do not move in the same steps.
const ASLEEP: Duration = Duration::from_secs(1);

/// Whether the screen is locked. If Windows does not say, the answer is no.
pub(super) fn is_locked() -> bool {
    let mut info = PWSTR::null();
    let mut size = 0;
    // SAFETY: Windows writes a pointer to its answer and the size of it, and gets the memory back.
    unsafe {
        let asked = WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut info,
            &mut size,
        );
        if asked.is_err() || info.is_null() {
            return false;
        }
        let is_whole = size as usize >= size_of::<WTSINFOEXW>();
        let is_locked = is_whole && {
            let info = info.0.cast::<WTSINFOEXW>().read_unaligned();
            info.Level == 1
                && info.Data.WTSInfoExLevel1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK
        };
        WTSFreeMemory(info.0.cast());
        is_locked
    }
}

/// Says when the screen was locked or the PC slept.
pub(super) struct Presence {
    slept: Duration,
}

impl Presence {
    pub(super) fn new() -> Self {
        Self { slept: slept() }
    }

    pub(super) fn is_away(&self) -> bool {
        slept() > self.slept + ASLEEP || is_locked()
    }
}

/// How long the PC slept since it was started.
fn slept() -> Duration {
    let mut awake = 0;
    // SAFETY: only reads the clocks. The first one stands still while the PC sleeps and counts in units
    // of 100 ns.
    let always = unsafe {
        let _ = QueryUnbiasedInterruptTime(&mut awake);
        Duration::from_millis(GetTickCount64())
    };
    always.saturating_sub(Duration::from_micros(awake / 10))
}

/// Keeps the screen on until it is dropped. It belongs to the thread that made it.
pub(super) struct Awake(std::marker::PhantomData<*const ()>);

impl Awake {
    pub(super) fn new() -> Self {
        // SAFETY: only sets flags of this thread.
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED)
        };
        Self(std::marker::PhantomData)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: as in `new`.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}
