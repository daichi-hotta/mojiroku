//! Stream captured audio to disk and mix tracks for playback (ADR-0023).

#[cfg(any(target_os = "macos", test))]
pub mod capture_loss;
pub mod mix;
pub mod spool;
#[cfg(any(windows, test))]
pub(crate) mod timeline;
