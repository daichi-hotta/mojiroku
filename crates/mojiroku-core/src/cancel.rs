//! 実行中の重い処理の中断（Issue #114）。
//!
//! ジョブワーカーは処理を 1 本のスレッド（`spawn_blocking`）で最後まで回す。そのスレッドに
//! 中断フラグを結び付けておき（[`scope`]）、コアは次の 2 か所でフラグを見る。
//! - 段階の境目（デコード → 文字起こし → 話者分離 → マージ）: [`check`]
//! - whisper の推論中: whisper.cpp の abort コールバック（`stt` がフラグのポインタを渡す）
//!
//! 話者分離（sherpa-onnx）は途中で止める手段が無いので、次の境目で止まる。
//! フラグはスレッドローカルに置く。パイプラインは内部でスレッドを分けないので、
//! 呼び出しの引数を増やさずに全段へ届く。

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::{CoreError, Result};

thread_local! {
    static CURRENT: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// このスレッドで動く処理に中断フラグを結び付ける。戻り値を落とすと外れる。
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

/// このスレッドの中断フラグ（結び付いていなければ None）。
pub fn current() -> Option<Arc<AtomicBool>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// 中断が求められていれば `CoreError::Cancelled`。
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
