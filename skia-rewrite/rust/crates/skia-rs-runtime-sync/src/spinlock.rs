//! Spinlock implementation matching `src/core/SkSpinlock.cpp`.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Contended acquire spin-loop operating on a raw atomic byte lock flag
/// (matching `SkSpinlock::contendedAcquire()` with `std::atomic<bool>`).
///
/// Uses TTAS (Test-and-Test-and-Set) so waiting cores spin on relaxed reads
/// (keeping the cache line in MESI Shared state) rather than issuing `lock xchg`
/// invalidation storms on every iteration.
#[inline]
pub fn contended_acquire_u8(locked: &AtomicU8) {
    loop {
        while locked.load(Ordering::Relaxed) != 0 {
            core::hint::spin_loop();
        }
        if locked.swap(1, Ordering::Acquire) == 0 {
            return;
        }
        core::hint::spin_loop();
    }
}

/// Contended acquire spin-loop operating on a Rust `AtomicBool`.
///
/// Uses TTAS (Test-and-Test-and-Set) to avoid MESI cache-line invalidation storms.
#[inline]
pub fn contended_acquire_bool(locked: &AtomicBool) {
    loop {
        while locked.load(Ordering::Relaxed) {
            core::hint::spin_loop();
        }
        if !locked.swap(true, Ordering::Acquire) {
            return;
        }
        core::hint::spin_loop();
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

    #[test]
    fn ttas_contended_acquire_direct_and_release() {
        let u8_flag = AtomicU8::new(0);
        contended_acquire_u8(&u8_flag);
        assert_eq!(u8_flag.load(Ordering::SeqCst), 1);
        u8_flag.store(0, Ordering::Release);

        let bool_flag = AtomicBool::new(false);
        contended_acquire_bool(&bool_flag);
        assert!(bool_flag.load(Ordering::SeqCst));
        bool_flag.store(false, Ordering::Release);
    }
}
