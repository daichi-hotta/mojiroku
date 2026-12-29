//! Whether the user types a password now. Windows itself does not know, but the apps tell screen readers
//! through UI Automation, and it answers us too.

use std::sync::{mpsc, Mutex, PoisonError};
use std::time::Duration;

use windows::core::Interface;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, UIA_E_ELEMENTNOTAVAILABLE,
};

/// How long the app in front has for its answer.
const ANSWER: Duration = Duration::from_millis(250);
/// The same for the thread, with some time for its own work.
const PATIENCE: Duration = Duration::from_millis(400);

type Question = mpsc::Sender<Option<bool>>;

/// The thread that asks. An app that hangs must not stop the dictation.
static ASKS: Mutex<Option<mpsc::Sender<Question>>> = Mutex::new(None);

/// The first question loads UI Automation. That may take longer than a dictation waits for its answer.
pub(super) fn get_ready() {
    std::thread::spawn(is_password_field);
}

/// Also `true` if the app in front does not answer in time. An app that knows no password fields says no.
pub(super) fn is_password_field() -> bool {
    ask().unwrap_or(true)
}

/// The same right after a text went in. The app may be busy with it, and nobody waits for the answer.
pub(super) fn is_password_field_after_text() -> bool {
    (0..4).find_map(|_| ask()).unwrap_or(true)
}

/// Nothing if nobody knows.
fn ask() -> Option<bool> {
    let (question, answer) = mpsc::channel();
    {
        let mut asks = ASKS.lock().unwrap_or_else(PoisonError::into_inner);
        let thread = asks.get_or_insert_with(|| {
            let (thread, questions) = mpsc::channel();
            std::thread::spawn(move || answer_all(&questions));
            thread
        });
        if thread.send(question).is_err() {
            *asks = None;
            return None;
        }
    }
    answer.recv_timeout(PATIENCE).ok().flatten()
}

fn answer_all(questions: &mpsc::Receiver<Question>) {
    // SAFETY: this thread uses COM only here, and until the app ends.
    let automation = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        automation()
    };
    if let Err(error) = &automation {
        eprintln!("dictation password fields: {error}");
    }
    while let Ok(mut question) = questions.recv() {
        // Nobody waits any more for those that piled up.
        while let Ok(newer) = questions.try_recv() {
            question = newer;
        }
        let answer = automation.as_ref().ok().and_then(is_in_password_field);
        let _ = question.send(answer);
    }
}

unsafe fn automation() -> windows::core::Result<IUIAutomation> {
    let automation: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    let limit = ANSWER.as_millis() as u32;
    automation.SetConnectionTimeout(limit)?;
    automation.SetTransactionTimeout(limit)?;
    automation.cast()
}

fn is_in_password_field(automation: &IUIAutomation) -> Option<bool> {
    let ask = || {
        // SAFETY: a valid object of this thread.
        let field = match unsafe { automation.GetFocusedElement() } {
            // Nothing has the keyboard.
            Err(error) if error.code().is_ok() => return Ok(false),
            field => field?,
        };
        // SAFETY: as above.
        unsafe { field.CurrentIsPassword() }.map(|is_password| is_password.as_bool())
    };
    // An app may draw its field anew between the two questions. After any other error nobody knows.
    ask()
        .or_else(|error| match error.code().0 as u32 {
            UIA_E_ELEMENTNOTAVAILABLE => ask(),
            _ => Err(error),
        })
        .inspect_err(|error| eprintln!("dictation password field: {error}"))
        .ok()
}
