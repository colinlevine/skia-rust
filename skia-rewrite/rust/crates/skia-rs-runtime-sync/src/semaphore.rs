//! Lightweight semaphore and OS-backed blocking semaphore matching `src/core/SkSemaphore.cpp`.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};

#[derive(Debug)]
struct OsSemaphoreState {
    count: i64,
    waiters: usize,
}

/// Blocking semaphore backed by `std::sync::Mutex` and `std::sync::Condvar`.
///
/// Replaces the platform-specific `SkSemaphore::OSSemaphore` (`sem_t` / `dispatch_semaphore_t`
/// / `HANDLE`) with portable, safe Rust synchronization primitives.
#[derive(Debug)]
pub struct OsSemaphore {
    state: Mutex<OsSemaphoreState>,
    cvar: Condvar,
}

impl OsSemaphore {
    /// Creates a new blocking semaphore with the given initial count.
    pub fn new(initial_count: i32) -> Self {
        Self {
            state: Mutex::new(OsSemaphoreState {
                count: initial_count as i64,
                waiters: 0,
            }),
            cvar: Condvar::new(),
        }
    }

    /// Increments the semaphore count by `n` (no-op if `n <= 0`) and wakes up to `n` waiters.
    pub fn signal(&self, n: i32) {
        if n <= 0 {
            return;
        }
        let (to_wake, wake_all) = {
            let mut state = match self.state.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            state.count += n as i64;
            let to_wake = state.waiters.min(n as usize);
            let wake_all = to_wake > 1 && to_wake >= state.waiters;
            (to_wake, wake_all)
        };
        // Notify AFTER dropping `self.state` lock to avoid waking threads straight
        // into a contending mutex acquisition (double-futex lock convoy).
        if to_wake == 0 {
            return;
        }
        if to_wake == 1 {
            self.cvar.notify_one();
        } else if wake_all {
            self.cvar.notify_all();
        } else {
            for _ in 0..to_wake {
                self.cvar.notify_one();
            }
        }
    }

    /// Decrements the semaphore count, blocking until the count is positive.
    pub fn wait(&self) {
        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        while state.count <= 0 {
            state.waiters += 1;
            state = match self.cvar.wait(state) {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            state.waiters -= 1;
        }
        state.count -= 1;
    }

    /// Attempts to decrement the semaphore without blocking.
    pub fn try_wait(&self) -> bool {
        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if state.count > 0 {
            state.count -= 1;
            true
        } else {
            false
        }
    }
}

/// Fast-path atomic `try_wait` matching `SkSemaphore::try_wait()`.
///
/// If the counter is positive, attempts a weak CAS decrement with `Acquire` ordering.
#[inline]
pub fn try_wait_atomic(count: &AtomicI32) -> bool {
    let current = count.load(Ordering::Relaxed);
    if current > 0 {
        count
            .compare_exchange_weak(current, current - 1, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
    } else {
        false
    }
}

/// Strong atomic `try_wait` that loops on spurious CAS failures.
#[inline]
pub fn try_wait_atomic_strong(count: &AtomicI32) -> bool {
    let mut current = count.load(Ordering::Relaxed);
    while current > 0 {
        match count.compare_exchange_weak(current, current - 1, Ordering::Acquire, Ordering::Relaxed)
        {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
    false
}

/// Preshing lightweight semaphore matching `SkSemaphore`:
/// avoids interacting with `OsSemaphore` unless sleeping or waking threads.
#[derive(Debug)]
pub struct Semaphore {
    count: AtomicI32,
    os_sem: OnceLock<OsSemaphore>,
}

impl Semaphore {
    /// Creates a new lightweight semaphore with the given initial count.
    pub const fn new(initial_count: i32) -> Self {
        Self {
            count: AtomicI32::new(initial_count),
            os_sem: OnceLock::new(),
        }
    }

    #[inline]
    fn get_os(&self) -> &OsSemaphore {
        self.os_sem.get_or_init(|| OsSemaphore::new(0))
    }

    /// Increments the counter by `n` and wakes waiting threads if needed.
    #[inline]
    pub fn signal(&self, n: i32) {
        let prev = self.count.fetch_add(n, Ordering::Release);
        let to_signal = (-prev).min(n);
        if to_signal > 0 {
            self.get_os().signal(to_signal);
        }
    }

    /// Decrements the counter by 1, blocking if no permits are available.
    #[inline]
    pub fn wait(&self) {
        if self.count.fetch_sub(1, Ordering::Acquire) <= 0 {
            self.get_os().wait();
        }
    }

    /// Attempts to decrement the counter by 1 without blocking.
    #[inline]
    pub fn try_wait(&self) -> bool {
        try_wait_atomic_strong(&self.count)
    }
}

impl Default for Semaphore {
    fn default() -> Self {
        Self::new(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn os_semaphore_basic_signal_wait() {
        let sem = OsSemaphore::new(0);
        assert!(!sem.try_wait());
        sem.signal(0);
        assert!(!sem.try_wait());
        sem.signal(-5);
        assert!(!sem.try_wait());

        sem.signal(3);
        assert!(sem.try_wait());
        sem.wait();
        sem.wait();
        assert!(!sem.try_wait());
    }

    #[test]
    fn os_semaphore_multi_waiter_wakeup() {
        let sem = Arc::new(OsSemaphore::new(0));
        let woken = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..6 {
            let sem = Arc::clone(&sem);
            let woken = Arc::clone(&woken);
            handles.push(thread::spawn(move || {
                sem.wait();
                woken.fetch_add(1, Ordering::SeqCst);
            }));
        }
        // Signal in two batches (partial wake then full wake).
        sem.signal(2);
        sem.signal(4);
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(woken.load(Ordering::SeqCst), 6);
    }

    #[test]
    fn lightweight_semaphore_producer_consumer() {
        let sem = Arc::new(Semaphore::new(0));
        let total = Arc::new(AtomicUsize::new(0));
        let mut consumers = Vec::new();
        for _ in 0..4 {
            let sem = Arc::clone(&sem);
            let total = Arc::clone(&total);
            consumers.push(thread::spawn(move || {
                for _ in 0..500 {
                    sem.wait();
                    total.fetch_add(1, Ordering::Relaxed);
                }
            }));
        }

        // Produce 2000 permits across mixed single and batch signals.
        for i in 0..1000 {
            if i % 5 == 0 {
                sem.signal(5);
            } else {
                sem.signal(1);
            }
        }
        // Remaining 2000 - (200*5 + 800*1) = 200 permits
        sem.signal(200);

        for c in consumers {
            c.join().unwrap();
        }
        assert_eq!(total.load(Ordering::SeqCst), 2000);
        assert!(!sem.try_wait());
    }

    #[test]
    fn try_wait_atomic_decrements_only_when_positive() {
        let count = AtomicI32::new(2);
        assert!(try_wait_atomic_strong(&count));
        assert!(try_wait_atomic_strong(&count));
        assert!(!try_wait_atomic(&count));
        assert_eq!(count.load(Ordering::SeqCst), 0);

        count.store(-3, Ordering::SeqCst);
        assert!(!try_wait_atomic(&count));
        assert_eq!(count.load(Ordering::SeqCst), -3);
    }

    #[test]
    fn os_semaphore_high_contention_notify_after_unlock() {
        // Stress-tests notify-after-unlock across single, partial-batch, and full-batch wakeups.
        let sem = Arc::new(OsSemaphore::new(0));
        let consumed = Arc::new(AtomicUsize::new(0));
        const CONSUMERS: usize = 8;
        const PER_CONSUMER: usize = 250;
        const TOTAL: usize = CONSUMERS * PER_CONSUMER;

        let mut handles = Vec::new();
        for _ in 0..CONSUMERS {
            let sem = Arc::clone(&sem);
            let consumed = Arc::clone(&consumed);
            handles.push(thread::spawn(move || {
                for _ in 0..PER_CONSUMER {
                    sem.wait();
                    consumed.fetch_add(1, Ordering::Relaxed);
                }
            }));
        }

        let mut produced = 0usize;
        let mut step = 1usize;
        while produced < TOTAL {
            let batch = step.min(TOTAL - produced);
            sem.signal(batch as i32);
            produced += batch;
            step = (step % 10) + 1;
        }

        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(consumed.load(Ordering::SeqCst), TOTAL);
        assert!(!sem.try_wait());
    }
}
