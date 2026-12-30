//! Cancel heavy work in progress (Issue #114).
//!
//! The worker binds a flag to its spawn_blocking thread with scope. Check it between pipeline
//! stages and in Whisper's abort callback.
//!
//! Sherpa can only stop at the next boundary. Thread-local state reaches every stage because the
//! pipeline stays on the worker thread.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::{CoreError, Result};

thread_local! {
    static CURRENT: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Bind a flag to this thread until the guard drops.
pub fn scope(flag: Arc<AtomicBool>) -> ScopeGuard {
    let prev = CURRENT.with(|c| c.replace(Some(flag)));
    ScopeGuard { prev }
}

pub struct ScopeGuard {
    prev: Option<Arc<AtomicBool>>,
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        let prev = self.prev.take();
        CURRENT.with(|c| *c.borrow_mut() = prev);
    }
}

/// This thread's cancellation flag, if any.
pub fn current() -> Option<Arc<AtomicBool>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Return CoreError::Cancelled on request.
pub fn check() -> Result<()> {
    if current().is_some_and(|f| f.load(Ordering::Relaxed)) {
        Err(CoreError::Cancelled)
    } else {
        Ok(())
    }
}

/// Cancel flags by key, for work that is not a queued job (Issue #223: a running local summary
/// for one recording). The app keeps one registry; the work holds a [`Ticket`] while it runs and
/// checks it before writing its result, so a cancelled redo never replaces the saved minutes.
#[derive(Default)]
pub struct Registry {
    flags: std::sync::Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>,
}

impl Registry {
    /// Start work under `key`. A newer `begin` for the same key takes the key over; cancelling
    /// then reaches only the newer work.
    pub fn begin(&self, key: &str) -> Ticket<'_> {
        let flag = Arc::new(AtomicBool::new(false));
        self.flags
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_owned(), Arc::clone(&flag));
        Ticket {
            registry: self,
            key: key.to_owned(),
            flag,
        }
    }

    /// Ask the running work under `key` to stop. `false` when nothing runs under it.
    pub fn cancel(&self, key: &str) -> bool {
        match self
            .flags
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
        {
            Some(flag) => {
                flag.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Ask every running work whose key `matches` to stop.
    pub fn cancel_where(&self, matches: impl Fn(&str) -> bool) {
        let flags = self.flags.lock().unwrap_or_else(|e| e.into_inner());
        for (_, flag) in flags.iter().filter(|(key, _)| matches(key)) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// Whether a [`Ticket`] for `key` is open, i.e. work runs under it (Issue #294: a transcript
    /// line is not edited while its minutes are being made).
    pub fn is_running(&self, key: &str) -> bool {
        self.flags
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(key)
    }
}

/// One piece of running work in a [`Registry`]. Dropping it removes the key (unless newer work
/// took the key over).
pub struct Ticket<'a> {
    registry: &'a Registry,
    key: String,
    flag: Arc<AtomicBool>,
}

impl Ticket<'_> {
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }

    /// For [`scope`] on the thread that does the work.
    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }

    /// `CoreError::Cancelled` once cancelled. Call before writing the result.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(CoreError::Cancelled)
        } else {
            Ok(())
        }
    }
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        let mut flags = self
            .registry
            .flags
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if flags
            .get(&self.key)
            .is_some_and(|f| Arc::ptr_eq(f, &self.flag))
        {
            flags.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_cancels_only_the_running_work_for_its_key() {
        let registry = Registry::default();
        assert!(!registry.cancel("r1"), "nothing runs yet");
        let a = registry.begin("r1");
        let b = registry.begin("r2");
        assert!(registry.cancel("r1"));
        assert!(a.is_cancelled());
        assert!(matches!(a.check(), Err(CoreError::Cancelled)));
        assert!(a.flag().load(Ordering::Relaxed));
        assert!(!b.is_cancelled());
        assert!(b.check().is_ok());
        drop(a);
        assert!(
            !registry.cancel("r1"),
            "the finished work left the registry"
        );
    }

    #[test]
    fn is_running_follows_open_tickets_per_key() {
        let registry = Registry::default();
        assert!(!registry.is_running("r1"), "nothing runs yet");
        let ticket = registry.begin("r1");
        assert!(registry.is_running("r1"), "open ticket");
        assert!(!registry.is_running("r2"), "another recording");
        drop(ticket);
        assert!(!registry.is_running("r1"), "dropped ticket");
    }

    #[test]
    fn newer_work_takes_the_key_over() {
        let registry = Registry::default();
        let old = registry.begin("r1");
        let new = registry.begin("r1");
        // The old work ending must not drop the newer work's flag.
        drop(old);
        assert!(registry.cancel("r1"));
        assert!(new.is_cancelled());
    }

    #[test]
    fn check_follows_the_flag_only_inside_the_scope() {
        assert!(check().is_ok(), "no scope, never cancelled");
        let flag = Arc::new(AtomicBool::new(false));
        {
            let _g = scope(Arc::clone(&flag));
            assert!(check().is_ok());
            flag.store(true, Ordering::Relaxed);
            assert!(matches!(check(), Err(CoreError::Cancelled)));
        }
        assert!(check().is_ok(), "scope ended");
    }

    #[test]
    fn scope_is_per_thread() {
        let flag = Arc::new(AtomicBool::new(true));
        let _g = scope(flag);
        assert!(check().is_err());
        std::thread::spawn(|| assert!(check().is_ok()))
            .join()
            .unwrap();
    }
}
