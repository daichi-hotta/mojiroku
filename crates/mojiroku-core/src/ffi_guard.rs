//! Catch native exceptions from statically linked C++ inference engines.
//!
//! C++ exceptions crossing into Tokio's catch_unwind abort the process, as in three v0.3.0 crashes
//! (ADR-0021). Catch them in ffi_guard.cc and return an error code and message to Rust.
//!
//! Use a C-unwind trampoline so Rust panics can
//!   propagate normally. Avoid a catch-all in C++.
//! Catch only std::exception subclasses, including Whisper, Sherpa and ONNX errors. GGML_ABORT
//! calls abort directly.
//!   Only process isolation like mojiroku-llm can contain that signal.

use std::ffi::c_void;
use std::os::raw::c_char;

use crate::error::CoreError;

extern "C-unwind" {
    /// The implementation in ffi_guard.cc wraps f(ctx) in a C++ exception handler.
    fn mojiroku_cpp_guard(
        f: extern "C-unwind" fn(*mut c_void),
        ctx: *mut c_void,
        err: *mut c_char,
        err_len: usize,
    ) -> i32;

    /// Test hook throwing std::runtime_error.
    #[cfg(test)]
    fn mojiroku_cpp_guard_test_throw(ctx: *mut c_void);
}

/// Pass the closure through the trampoline. Set out only on success.
struct CallCtx<F, T> {
    f: Option<F>,
    out: Option<T>,
}

/// C-unwind lets both native exceptions and Rust panics cross the trampoline. Never use
/// catch_unwind here because foreign exceptions would abort.
extern "C-unwind" fn trampoline<F: FnOnce() -> T, T>(ctx: *mut c_void) {
    let ctx = unsafe { &mut *ctx.cast::<CallCtx<F, T>>() };
    let f = ctx.f.take().expect("ffi_guard: closure invoked twice");
    ctx.out = Some(f());
}

/// Run every Whisper and sherpa-onnx call inside this guard. Map C++ exceptions to
/// CoreError::Native and propagate Rust panics.
pub fn guard<T, F: FnOnce() -> T>(label: &str, f: F) -> Result<T, CoreError> {
    let mut err = [0u8; 512];
    let mut ctx = CallCtx::<F, T> {
        f: Some(f),
        out: None,
    };
    let rc = unsafe {
        mojiroku_cpp_guard(
            trampoline::<F, T>,
            (&mut ctx as *mut CallCtx<F, T>).cast(),
            err.as_mut_ptr().cast(),
            err.len(),
        )
    };
    match rc {
        0 => Ok(ctx
            .out
            .expect("ffi_guard: guard returned 0 without a result")),
        _ => {
            let end = err.iter().position(|&b| b == 0).unwrap_or(err.len());
            let what = String::from_utf8_lossy(&err[..end]).into_owned();
            Err(CoreError::Native {
                label: label.to_string(),
                what,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_through_return_value() {
        let v = guard("test", || 42).unwrap();
        assert_eq!(v, 42);
    }

    #[test]
    fn converts_cpp_exception_to_err() {
        // Trigger std::runtime_error through the C++ test hook.
        let r = guard("stt", || unsafe {
            mojiroku_cpp_guard_test_throw(std::ptr::null_mut())
        });
        let err = r.unwrap_err().to_string();
        assert!(
            err.contains("test exception from C++"),
            "unexpected error message: {err}"
        );
    }

    #[test]
    fn rust_panic_passes_through_unchanged() {
        // Rust panics pass through unchanged.
        let r = std::panic::catch_unwind(|| {
            let _ = guard("test", || panic!("rust panic passthrough"));
        });
        assert!(r.is_err());
    }
}
