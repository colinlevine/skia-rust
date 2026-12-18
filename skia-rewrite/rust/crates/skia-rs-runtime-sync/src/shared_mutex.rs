//! Reader-writer shared mutex matching `src/core/SkSharedMutex.cpp`.
//!
//! Provides both:
//! - The fast release-mode bit-packed atomic state machine (`fast_acquire`, `fast_release`,
//!   `fast_acquire_shared`, `fast_release_shared`) and standalone `SharedMutex`.
//! - The `SK_DEBUG`-mode `DebugSharedMutex` with thread-ID ownership tracking and
//!   two alternating shared queues.

use crate::semaphore::Semaphore;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

/// Bit-layout constants matching `SkSharedMutex.cpp` release mode.
pub const LOG_THREAD_COUNT: u32 = 10;
pub const SHARED_OFFSET: u32 = 0 * LOG_THREAD_COUNT;
pub const WAITING_EXCLUSIVE_OFFSET: u32 = 1 * LOG_THREAD_COUNT;
pub const WAITING_SHARED_OFFSET: u32 = 2 * LOG_THREAD_COUNT;
pub const SHARED_MASK: i32 = ((1 << LOG_THREAD_COUNT) - 1) << SHARED_OFFSET;
pub const WAITING_EXCLUSIVE_MASK: i32 = ((1 << LOG_THREAD_COUNT) - 1) << WAITING_EXCLUSIVE_OFFSET;
pub const WAITING_SHARED_MASK: i32 = ((1 << LOG_THREAD_COUNT) - 1) << WAITING_SHARED_OFFSET;

/// Release-mode `SkSharedMutex::acquire()` atomic transition.
///
/// Returns `true` if the caller must wait on `fExclusiveQueue`.
#[inline]
pub fn fast_acquire(queue_counts: &AtomicI32) -> bool {
    let old = queue_counts.fetch_add(1 << WAITING_EXCLUSIVE_OFFSET, Ordering::Acquire);
    (old & WAITING_EXCLUSIVE_MASK) > 0 || (old & SHARED_MASK) > 0
}

/// Release-mode `SkSharedMutex::release()` atomic transition.
///
/// Return value:
/// - `> 0`: signal `fSharedQueue` with this count of waiting shared readers.
/// - `-1`: signal `fExclusiveQueue` once.
/// - `0`: no threads to wake.
#[inline]
pub fn fast_release(queue_counts: &AtomicI32) -> i32 {
    let mut old = queue_counts.load(Ordering::Relaxed);
    let mut waiting_shared: i32;
    let mut new_counts: i32;
    loop {
        new_counts = old;
        new_counts -= 1 << WAITING_EXCLUSIVE_OFFSET;
        waiting_shared = (old & WAITING_SHARED_MASK) >> WAITING_SHARED_OFFSET;
        if waiting_shared > 0 {
            new_counts &= !WAITING_SHARED_MASK;
            new_counts |= waiting_shared << SHARED_OFFSET;
        }
        match queue_counts.compare_exchange_weak(
            old,
            new_counts,
            Ordering::Release,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(observed) => old = observed,
        }
    }

    if waiting_shared > 0 {
        waiting_shared
    } else if (new_counts & WAITING_EXCLUSIVE_MASK) > 0 {
        -1
    } else {
        0
    }
}

/// Release-mode `SkSharedMutex::acquireShared()` atomic transition.
///
/// Returns `true` if the caller must wait on `fSharedQueue`.
#[inline]
pub fn fast_acquire_shared(queue_counts: &AtomicI32) -> bool {
    let mut old = queue_counts.load(Ordering::Relaxed);
    let mut new_counts: i32;
    loop {
        new_counts = old;
        if (new_counts & WAITING_EXCLUSIVE_MASK) > 0 {
            new_counts += 1 << WAITING_SHARED_OFFSET;
        } else {
            new_counts += 1 << SHARED_OFFSET;
        }
        match queue_counts.compare_exchange_weak(
            old,
            new_counts,
            Ordering::Acquire,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(observed) => old = observed,
        }
    }

    (new_counts & WAITING_EXCLUSIVE_MASK) > 0
}

/// Release-mode `SkSharedMutex::releaseShared()` atomic transition.
///
/// Returns `true` if the caller must signal `fExclusiveQueue` once.
#[inline]
pub fn fast_release_shared(queue_counts: &AtomicI32) -> bool {
    let old = queue_counts.fetch_sub(1 << SHARED_OFFSET, Ordering::Release);
    ((old & SHARED_MASK) >> SHARED_OFFSET) == 1 && (old & WAITING_EXCLUSIVE_MASK) > 0
}

/// Standalone high-performance `SharedMutex` matching release-mode `SkSharedMutex`.
#[derive(Debug, Default)]
pub struct SharedMutex {
    queue_counts: AtomicI32,
    shared_queue: Semaphore,
    exclusive_queue: Semaphore,
}

impl SharedMutex {
    pub const fn new() -> Self {
        Self {
            queue_counts: AtomicI32::new(0),
            shared_queue: Semaphore::new(0),
            exclusive_queue: Semaphore::new(0),
        }
    }

    pub fn acquire(&self) {
        if fast_acquire(&self.queue_counts) {
            self.exclusive_queue.wait();
        }
    }

    pub fn release(&self) {
        let signal = fast_release(&self.queue_counts);
        if signal > 0 {
            self.shared_queue.signal(signal);
        } else if signal < 0 {
            self.exclusive_queue.signal(1);
        }
    }

    pub fn acquire_shared(&self) {
        if fast_acquire_shared(&self.queue_counts) {
            self.shared_queue.wait();
        }
    }

    pub fn release_shared(&self) {
        if fast_release_shared(&self.queue_counts) {
            self.exclusive_queue.signal(1);
        }
    }
}

/// Status returned by `DebugSharedMutex` operations to report contract violations
/// without panicking across FFI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedMutexStatus {
    Ok = 0,
    AlreadyHoldsShared = 1,
    AlreadyHoldsExclusive = 2,
    NotHeldExclusive = 3,
    AlreadyWaitingShared = 4,
    NotHeldShared = 5,
}

#[derive(Debug, Default)]
struct ThreadIdSet {
    ids: Vec<i64>,
}

impl ThreadIdSet {
    fn find(&self, tid: i64) -> bool {
        self.ids.contains(&tid)
    }

    fn try_add(&mut self, tid: i64) -> bool {
        if self.ids.contains(&tid) {
            return false;
        }
        self.ids.push(tid);
        true
    }

    fn try_remove(&mut self, tid: i64) -> bool {
        if let Some(pos) = self.ids.iter().position(|&id| id == tid) {
            self.ids.remove(pos);
            true
        } else {
            false
        }
    }

    fn count(&self) -> usize {
        self.ids.len()
    }
}

#[derive(Debug, Default)]
struct DebugState {
    current_shared: ThreadIdSet,
    waiting_exclusive: ThreadIdSet,
    waiting_shared: ThreadIdSet,
    shared_queue_select: usize,
}

/// Debug shared mutex matching `#ifdef SK_DEBUG` in `src/core/SkSharedMutex.cpp`.
///
/// Tracks per-thread shared/exclusive ownership and alternates between two shared
/// queues so readers arriving after a writer wait until the writer completes.
#[derive(Debug)]
pub struct DebugSharedMutex {
    state: Mutex<DebugState>,
    shared_queue: [Semaphore; 2],
    exclusive_queue: Semaphore,
}

impl DebugSharedMutex {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(DebugState::default()),
            shared_queue: [Semaphore::new(0), Semaphore::new(0)],
            exclusive_queue: Semaphore::new(0),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, DebugState> {
        match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    pub fn acquire(&self, thread_id: i64) -> SharedMutexStatus {
        let (current_shared_count, waiting_exclusive_count) = {
            let mut st = self.lock_state();
            if st.current_shared.find(thread_id) {
                return SharedMutexStatus::AlreadyHoldsShared;
            }
            if !st.waiting_exclusive.try_add(thread_id) {
                return SharedMutexStatus::AlreadyHoldsExclusive;
            }
            (st.current_shared.count(), st.waiting_exclusive.count())
        };

        if current_shared_count > 0 || waiting_exclusive_count > 1 {
            self.exclusive_queue.wait();
        }
        SharedMutexStatus::Ok
    }

    pub fn release(&self, thread_id: i64) -> SharedMutexStatus {
        let (shared_waiting_count, exclusive_waiting_count, shared_queue_select) = {
            let mut st = self.lock_state();
            if st.current_shared.count() != 0 {
                return SharedMutexStatus::NotHeldExclusive;
            }
            if !st.waiting_exclusive.try_remove(thread_id) {
                return SharedMutexStatus::NotHeldExclusive;
            }
            let exclusive_waiting_count = st.waiting_exclusive.count();
            let shared_waiting_count = st.waiting_shared.count();
            // Swap waiting_shared and current_shared using split borrows.
            let DebugState {
                ref mut current_shared,
                ref mut waiting_shared,
                ref mut shared_queue_select,
                ..
            } = *st;
            std::mem::swap(waiting_shared, current_shared);
            let select = *shared_queue_select;
            if shared_waiting_count > 0 {
                *shared_queue_select = 1 - select;
            }
            (shared_waiting_count, exclusive_waiting_count, select)
        };

        if shared_waiting_count > 0 {
            self.shared_queue[shared_queue_select].signal(shared_waiting_count as i32);
        } else if exclusive_waiting_count > 0 {
            self.exclusive_queue.signal(1);
        }
        SharedMutexStatus::Ok
    }

    pub fn is_held(&self, thread_id: i64) -> bool {
        let st = self.lock_state();
        st.current_shared.count() == 0 && st.waiting_exclusive.find(thread_id)
    }

    pub fn acquire_shared(&self, thread_id: i64) -> SharedMutexStatus {
        let (exclusive_waiting_count, shared_queue_select) = {
            let mut st = self.lock_state();
            let exclusive_waiting_count = st.waiting_exclusive.count();
            if exclusive_waiting_count > 0 {
                if !st.waiting_shared.try_add(thread_id) {
                    return SharedMutexStatus::AlreadyWaitingShared;
                }
            } else if !st.current_shared.try_add(thread_id) {
                return SharedMutexStatus::AlreadyHoldsShared;
            }
            (exclusive_waiting_count, st.shared_queue_select)
        };

        if exclusive_waiting_count > 0 {
            self.shared_queue[shared_queue_select].wait();
        }
        SharedMutexStatus::Ok
    }

    pub fn release_shared(&self, thread_id: i64) -> SharedMutexStatus {
        let (current_shared_count, waiting_exclusive_count) = {
            let mut st = self.lock_state();
            if !st.current_shared.try_remove(thread_id) {
                return SharedMutexStatus::NotHeldShared;
            }
            (st.current_shared.count(), st.waiting_exclusive.count())
        };

        if current_shared_count == 0 && waiting_exclusive_count > 0 {
            self.exclusive_queue.signal(1);
        }
        SharedMutexStatus::Ok
    }

    pub fn is_held_shared(&self, thread_id: i64) -> bool {
        let st = self.lock_state();
        st.current_shared.find(thread_id)
    }
}

impl Default for DebugSharedMutex {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thread_id::current_thread_id;
    use std::sync::{Arc, Mutex as StdMutex};
    use std::thread;

    #[test]
    fn fast_shared_mutex_basic() {
        let sm = SharedMutex::new();
        sm.acquire();
        sm.release();
        sm.acquire_shared();
        sm.acquire_shared();
        sm.release_shared();
        sm.release_shared();
    }

    #[test]
    fn fast_shared_mutex_multithreaded_consistency() {
        // Mirrors SkSharedMutexTest.cpp:SkSharedMutexMultiThreaded
        const SHARED_SIZE: usize = 10;
        let sm = Arc::new(SharedMutex::new());
        let data = Arc::new(StdMutex::new([0i32; SHARED_SIZE]));
        let writer_value = Arc::new(AtomicI32::new(0));

        // Use AtomicI32 array to verify consistent snapshot across readers without extra lock.
        let shared: Arc<Vec<AtomicI32>> =
            Arc::new((0..SHARED_SIZE).map(|_| AtomicI32::new(0)).collect());

        let mut handles = Vec::new();
        for thread_index in 0..8 {
            let sm = Arc::clone(&sm);
            let shared = Arc::clone(&shared);
            let writer_value = Arc::clone(&writer_value);
            handles.push(thread::spawn(move || {
                if thread_index % 4 != 0 {
                    for _ in 0..5_000 {
                        sm.acquire_shared();
                        let v = shared[0].load(Ordering::Relaxed);
                        for item in shared.iter().skip(1) {
                            assert_eq!(v, item.load(Ordering::Relaxed));
                        }
                        sm.release_shared();
                    }
                } else {
                    for _ in 0..5_000 {
                        sm.acquire();
                        let next = writer_value.fetch_add(1, Ordering::Relaxed) + 1;
                        for item in shared.iter() {
                            item.store(next, Ordering::Relaxed);
                        }
                        sm.release();
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(writer_value.load(Ordering::SeqCst), 10_000);
        for item in shared.iter() {
            assert_eq!(item.load(Ordering::SeqCst), 10_000);
        }
        let _ = data;
    }

    #[test]
    fn debug_shared_mutex_contract_checks() {
        let sm = DebugSharedMutex::new();
        let tid = current_thread_id();
        assert!(!sm.is_held(tid));
        assert!(!sm.is_held_shared(tid));
        assert_eq!(sm.release(tid), SharedMutexStatus::NotHeldExclusive);
        assert_eq!(sm.release_shared(tid), SharedMutexStatus::NotHeldShared);

        assert_eq!(sm.acquire(tid), SharedMutexStatus::Ok);
        assert!(sm.is_held(tid));
        assert_eq!(sm.acquire(tid), SharedMutexStatus::AlreadyHoldsExclusive);
        assert_eq!(sm.release(tid), SharedMutexStatus::Ok);
        assert!(!sm.is_held(tid));

        assert_eq!(sm.acquire_shared(tid), SharedMutexStatus::Ok);
        assert!(sm.is_held_shared(tid));
        assert_eq!(sm.acquire_shared(tid), SharedMutexStatus::AlreadyHoldsShared);
        assert_eq!(sm.acquire(tid), SharedMutexStatus::AlreadyHoldsShared);
        assert_eq!(sm.release_shared(tid), SharedMutexStatus::Ok);
        assert!(!sm.is_held_shared(tid));
    }

    #[test]
    fn debug_shared_mutex_multithreaded_consistency() {
        const SHARED_SIZE: usize = 8;
        let sm = Arc::new(DebugSharedMutex::new());
        let shared: Arc<Vec<AtomicI32>> =
            Arc::new((0..SHARED_SIZE).map(|_| AtomicI32::new(0)).collect());
        let writer_value = Arc::new(AtomicI32::new(0));

        let mut handles = Vec::new();
        for thread_index in 0..8 {
            let sm = Arc::clone(&sm);
            let shared = Arc::clone(&shared);
            let writer_value = Arc::clone(&writer_value);
            handles.push(thread::spawn(move || {
                let tid = current_thread_id();
                if thread_index % 4 != 0 {
                    for _ in 0..2_000 {
                        assert_eq!(sm.acquire_shared(tid), SharedMutexStatus::Ok);
                        assert!(sm.is_held_shared(tid));
                        let v = shared[0].load(Ordering::Relaxed);
                        for item in shared.iter().skip(1) {
                            assert_eq!(v, item.load(Ordering::Relaxed));
                        }
                        assert_eq!(sm.release_shared(tid), SharedMutexStatus::Ok);
                    }
                } else {
                    for _ in 0..2_000 {
                        assert_eq!(sm.acquire(tid), SharedMutexStatus::Ok);
                        assert!(sm.is_held(tid));
                        let next = writer_value.fetch_add(1, Ordering::Relaxed) + 1;
                        for item in shared.iter() {
                            item.store(next, Ordering::Relaxed);
                        }
                        assert_eq!(sm.release(tid), SharedMutexStatus::Ok);
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(writer_value.load(Ordering::SeqCst), 4_000);
        for item in shared.iter() {
            assert_eq!(item.load(Ordering::SeqCst), 4_000);
        }
    }
}
