//! Quitting while a model loads or runs must not crash. Only for macOS: Windows ends the other threads
//! first and destroys nothing.
//!
//! `exit` destroys the static data of Whisper, ggml and ONNX Runtime while the thread of a job may
//! still be inside them, and macOS then reports a crash. The threads end with the process anyway, and
//! the system takes back their memory. A job that was cut off starts again with the app (ADR-0024).

/// From here on `exit` ends the process without that cleanup. Call it last, when everything worth
/// keeping is saved.
///
/// Functions given to `atexit` run in reverse order, so this one comes before the cleanup of anything
/// that is loaded already. Tauri still gets to do its own cleanup and to start the app again after an
/// update, because it does both before `exit`.
pub fn skip_cleanup() {
    // SAFETY: `end` takes nothing, does not unwind and stays in memory as long as the process.
    if unsafe { libc::atexit(end) } != 0 {
        eprintln!("quit: the cleanup of the models cannot be skipped");
    }
}

/// `atexit` does not say with which code, but the app never quits with another one than 0.
extern "C" fn end() {
    // SAFETY: ends the process at once, whatever the other threads do.
    unsafe { libc::_exit(0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEANUP_RAN: i32 = 7;

    extern "C" fn cleanup_of_a_library() {
        // SAFETY: as in `end`.
        unsafe { libc::_exit(CLEANUP_RAN) }
    }

    /// Only for the test below, because it ends the process.
    #[test]
    #[ignore = "ends the process"]
    fn quits() {
        // SAFETY: as in `skip_cleanup`.
        assert_eq!(unsafe { libc::atexit(cleanup_of_a_library) }, 0);
        if std::env::var_os("SKIP_CLEANUP").is_some() {
            skip_cleanup();
        }
        std::process::exit(0);
    }

    #[test]
    fn the_cleanup_of_the_libraries_does_not_run() {
        let quit = |skip: bool| {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", "quit::tests::quits", "--ignored"]);
            if skip {
                child.env("SKIP_CLEANUP", "1");
            }
            child.output().unwrap().status.code()
        };
        assert_eq!(quit(false), Some(CLEANUP_RAN));
        assert_eq!(quit(true), Some(0));
    }
}
