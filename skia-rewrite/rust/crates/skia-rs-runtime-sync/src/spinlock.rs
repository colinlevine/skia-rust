//! Spinlock implementation matching `src/core/SkSpinlock.cpp`.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Contended acquire spin-loop operating on a raw atomic byte lock flag
/// (matching `SkSpinlock::contendedAcquire()` with `std::atomic<bool>`).
#[inline]
pub fn contended_acquire_u8(locked: &AtomicU8) {
    while locked.swap(1, Ordering::Acquire) != 0 {
        std::hint::spin_loop();
    }
}

/// Contended acquire spin-loop operating on a Rust `AtomicBool`.
#[inline]
pub fn contended_acquire_bool(locked: &AtomicBool) {
    while locked.swap(true, Ordering::Acquire) {
        std::hint::spin_loop();
    }
}

/// Lightweight spinlock matching Skia's `SkSpinlock`.
#[derive(Debug, Default)]
pub struct Spinlock {
    locked: AtomicBool,
}

impl Spinlock {
    /// Creates a new unlocked `Spinlock`.
    #[inline]
    pub const fn new() -> Self {
        Self {
            locked: AtomicBool::new(false),
        }
    }

    /// Acquires the spinlock, spinning with CPU pause hints when contended.
    #[inline]
    pub fn acquire(&self) {
        if self.locked.swap(true, Ordering::Acquire) {
            contended_acquire_bool(&self.locked);
        }
    }

    /// Attempts to acquire the spinlock without spinning.
    #[inline]
    pub fn try_acquire(&self) -> bool {
        !self.locked.swap(true, Ordering::Acquire)
    }

    /// Releases the spinlock.
    #[inline]
    pub fn release(&self) {
        self.locked.store(false, Ordering::Release);
    }

    /// Acquires the spinlock and returns an RAII guard that releases on drop.
    #[inline]
    pub fn lock(&self) -> SpinlockGuard<'_> {
        self.acquire();
        SpinlockGuard { lock: self }
    }
}

/// RAII guard matching `SkAutoSpinlock`.
pub struct SpinlockGuard<'a> {
    lock: &'a Spinlock,
}

impl Drop for SpinlockGuard<'_> {
    #[inline]
    fn drop(&mut self) {
        self.lock.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn basic_acquire_try_release() {
        let lock = Spinlock::new();
        assert!(lock.try_acquire());
        assert!(!lock.try_acquire());
        lock.release();
        lock.acquire();
        assert!(!lock.try_acquire());
        lock.release();
    }

    #[test]
    fn raii_guard_releases() {
        let lock = Spinlock::new();
        {
            let _guard = lock.lock();
            assert!(!lock.try_acquire());
        }
        assert!(lock.try_acquire());
        lock.release();
    }

    #[test]
    fn contended_u8_mutual_exclusion() {
        let flag = Arc::new(AtomicU8::new(0));
        let counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let flag = Arc::clone(&flag);
            let counter = Arc::clone(&counter);
            handles.push(thread::spawn(move || {
                for _ in 0..5_000 {
                    if flag.swap(1, Ordering::Acquire) != 0 {
                        contended_acquire_u8(&flag);
                    }
                    let v = counter.load(Ordering::Relaxed);
                    counter.store(v + 1, Ordering::Relaxed);
                    flag.store(0, Ordering::Release);
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(counter.load(Ordering::SeqCst), 8 * 5_000);
    }

    #[test]
    fn multithreaded_spinlock_mutual_exclusion() {
        let lock = Arc::new(Spinlock::new());
        let counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..6 {
            let lock = Arc::clone(&lock);
            let counter = Arc::clone(&counter);
            handles.push(thread::spawn(move || {
                for _ in 0..10_000 {
                    let _g = lock.lock();
                    let cur = counter.load(Ordering::Relaxed);
                    counter.store(cur + 1, Ordering::Relaxed);
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(counter.load(Ordering::SeqCst), 60_000);
    }
}
