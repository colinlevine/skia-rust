//! Multi-list FIFO/LIFO thread pool executor matching `src/core/SkExecutor.cpp`
//! and `src/core/SkExecutors.cpp`.

use crate::semaphore::Semaphore;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

/// Queue pop order for each work list in a `ThreadPool`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueOrder {
    /// Pop oldest item first (front of deque).
    Fifo = 0,
    /// Pop newest item first (back of deque).
    Lifo = 1,
}

/// Work item executable on a `ThreadPool`.
pub trait WorkItem: Send + 'static {
    fn execute(self);
}

impl WorkItem for Box<dyn FnOnce() + Send + 'static> {
    #[inline]
    fn execute(self) {
        self();
    }
}

/// Returns the number of online logical CPU cores (at least 1).
pub fn num_cores() -> usize {
    thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

enum PoolEntry<W> {
    Work(W),
    Shutdown,
}

struct SharedPool<W: WorkItem> {
    order: QueueOrder,
    num_work_lists: usize,
    allow_borrowing: bool,
    work_lists: Mutex<Vec<VecDeque<PoolEntry<W>>>>,
    work_available: Semaphore,
}

impl<W: WorkItem> SharedPool<W> {
    fn pop_next(&self) -> Option<PoolEntry<W>> {
        let mut lists = match self.work_lists.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        for list in lists.iter_mut() {
            if !list.is_empty() {
                return match self.order {
                    QueueOrder::Fifo => list.pop_front(),
                    QueueOrder::Lifo => list.pop_back(),
                };
            }
        }
        None
    }

    /// Pops and runs one item. Returns `false` if a shutdown sentinel was popped.
    fn do_work(&self) -> bool {
        match self.pop_next() {
            None => true,
            Some(PoolEntry::Shutdown) => false,
            Some(PoolEntry::Work(work)) => {
                work.execute();
                true
            }
        }
    }

    fn worker_loop(&self) {
        loop {
            self.work_available.wait();
            if !self.do_work() {
                break;
            }
        }
    }

    fn push_entry(&self, entry: PoolEntry<W>, work_list: i32) {
        let max_idx = (self.num_work_lists - 1) as i32;
        let idx = work_list.clamp(0, max_idx) as usize;
        {
            let mut lists = match self.work_lists.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            lists[idx].push_back(entry);
        }
        self.work_available.signal(1);
    }

    #[inline]
    fn borrow(&self) -> bool {
        if self.allow_borrowing && self.work_available.try_wait() {
            match self.pop_next() {
                Some(PoolEntry::Work(work)) => {
                    work.execute();
                    return true;
                }
                Some(PoolEntry::Shutdown) => {
                    // Preserve shutdown sentinel for a worker thread.
                    self.push_entry(PoolEntry::Shutdown, 0);
                    return false;
                }
                None => return false,
            }
        }
        // Match upstream `SkThreadPool::borrow()` 1:1: return immediately without
        // `thread::yield_now()` (`sched_yield` storm) or `core::hint::spin_loop()`
        // (`pause` triggers Intel VT-x PLE VMEXIT storms in tight `SkTaskGroup::wait()`
        // loops under hypervisors such as WSL2 Hyper-V).
        false
    }
}

/// Fixed-size multi-list FIFO/LIFO thread pool matching `SkThreadPool` in `SkExecutors.cpp`.
pub struct ThreadPool<W: WorkItem> {
    shared: Arc<SharedPool<W>>,
    threads: Vec<JoinHandle<()>>,
}

impl<W: WorkItem> ThreadPool<W> {
    /// Creates a new thread pool.
    ///
    /// - `num_work_lists < 1` is clamped to `1`.
    /// - `threads <= 0` uses `num_cores()`.
    pub fn new(order: QueueOrder, num_work_lists: i32, threads: i32, allow_borrowing: bool) -> Self {
        let num_lists = if num_work_lists < 1 {
            1usize
        } else {
            num_work_lists as usize
        };
        let num_threads = if threads > 0 {
            threads as usize
        } else {
            num_cores()
        };

        let mut lists = Vec::with_capacity(num_lists);
        for _ in 0..num_lists {
            lists.push(VecDeque::new());
        }

        let shared = Arc::new(SharedPool {
            order,
            num_work_lists: num_lists,
            allow_borrowing,
            work_lists: Mutex::new(lists),
            work_available: Semaphore::new(0),
        });

        let mut handles = Vec::with_capacity(num_threads);
        for _ in 0..num_threads {
            let shared_clone = Arc::clone(&shared);
            handles.push(thread::spawn(move || {
                shared_clone.worker_loop();
            }));
        }

        Self {
            shared,
            threads: handles,
        }
    }

    pub fn make_fifo(threads: i32, allow_borrowing: bool) -> Self {
        Self::new(QueueOrder::Fifo, 1, threads, allow_borrowing)
    }

    pub fn make_lifo(threads: i32, allow_borrowing: bool) -> Self {
        Self::new(QueueOrder::Lifo, 1, threads, allow_borrowing)
    }

    pub fn make_multi_list_fifo(num_work_lists: i32, threads: i32, allow_borrowing: bool) -> Self {
        Self::new(QueueOrder::Fifo, num_work_lists, threads, allow_borrowing)
    }

    pub fn make_multi_list_lifo(num_work_lists: i32, threads: i32, allow_borrowing: bool) -> Self {
        Self::new(QueueOrder::Lifo, num_work_lists, threads, allow_borrowing)
    }

    /// Adds a work item to the given priority work list (`0` = highest priority).
    /// Out-of-range `work_list` indices are clamped to `[0, num_work_lists - 1]`.
    pub fn add(&self, work: W, work_list: i32) {
        self.shared.push_entry(PoolEntry::Work(work), work_list);
    }

    /// Attempts to borrow and execute one queued work item on the calling thread.
    /// Returns `true` if a work item was executed.
    #[inline]
    pub fn borrow(&self) -> bool {
        self.shared.borrow()
    }

    pub fn thread_count(&self) -> usize {
        self.threads.len()
    }

    pub fn work_list_count(&self) -> usize {
        self.shared.num_work_lists
    }
}

impl<W: WorkItem> Drop for ThreadPool<W> {
    fn drop(&mut self) {
        for _ in 0..self.threads.len() {
            self.shared.push_entry(PoolEntry::Shutdown, 0);
        }
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type FnPool = ThreadPool<Box<dyn FnOnce() + Send + 'static>>;

    #[test]
    fn fifo_and_lifo_single_thread_ordering() {
        // Use entered + gate semaphores so all items are queued before the single worker starts popping.
        for (order, expected) in [
            (QueueOrder::Fifo, vec![0usize, 1, 2, 3, 4]),
            (QueueOrder::Lifo, vec![4usize, 3, 2, 1, 0]),
        ] {
            let entered = Arc::new(Semaphore::new(0));
            let gate = Arc::new(Semaphore::new(0));
            let results = Arc::new(Mutex::new(Vec::new()));
            let done = Arc::new(Semaphore::new(0));

            let pool = FnPool::new(order, 1, 1, false);
            let entered_c = Arc::clone(&entered);
            let gate_c = Arc::clone(&gate);
            pool.add(
                Box::new(move || {
                    entered_c.signal(1);
                    gate_c.wait();
                }),
                0,
            );
            entered.wait();

            for i in 0..5 {
                let results = Arc::clone(&results);
                let done = Arc::clone(&done);
                pool.add(
                    Box::new(move || {
                        results.lock().unwrap().push(i);
                        done.signal(1);
                    }),
                    0,
                );
            }
            gate.signal(1);
            for _ in 0..5 {
                done.wait();
            }
            drop(pool);
            assert_eq!(*results.lock().unwrap(), expected);
        }
    }

    #[test]
    fn multi_list_priority_high_before_low() {
        // Mirrors Skia's ExecutorTest.cpp priority ordering with a single worker + gate.
        for order in [QueueOrder::Fifo, QueueOrder::Lifo] {
            let entered = Arc::new(Semaphore::new(0));
            let gate = Arc::new(Semaphore::new(0));
            let results = Arc::new(Mutex::new(Vec::new()));
            let done = Arc::new(Semaphore::new(0));

            let pool = FnPool::new(order, 2, 1, false);
            let entered_c = Arc::clone(&entered);
            let gate_c = Arc::clone(&gate);
            pool.add(
                Box::new(move || {
                    entered_c.signal(1);
                    gate_c.wait();
                }),
                0,
            );
            entered.wait();

            // Enqueue low-priority (list 1) first, then high-priority (list 0).
            for i in 100..110 {
                let results = Arc::clone(&results);
                let done = Arc::clone(&done);
                pool.add(
                    Box::new(move || {
                        results.lock().unwrap().push(i);
                        done.signal(1);
                    }),
                    1,
                );
            }
            for i in 0..10 {
                let results = Arc::clone(&results);
                let done = Arc::clone(&done);
                pool.add(
                    Box::new(move || {
                        results.lock().unwrap().push(i);
                        done.signal(1);
                    }),
                    0,
                );
            }
            gate.signal(1);
            for _ in 0..20 {
                done.wait();
            }
            drop(pool);

            let out = results.lock().unwrap();
            assert_eq!(out.len(), 20);
            assert!(out[..10].iter().all(|&v| v < 100));
            assert!(out[10..].iter().all(|&v| v >= 100));
        }
    }

    #[test]
    fn work_list_index_clamping_and_defaults() {
        let pool = FnPool::new(QueueOrder::Fifo, 0, 0, true);
        assert_eq!(pool.work_list_count(), 1);
        assert!(pool.thread_count() >= 1);

        let count = Arc::new(AtomicUsize::new(0));
        let done = Arc::new(Semaphore::new(0));
        for wl in [-5, 0, 1, 99] {
            let count = Arc::clone(&count);
            let done = Arc::clone(&done);
            pool.add(
                Box::new(move || {
                    count.fetch_add(1, Ordering::Relaxed);
                    done.signal(1);
                }),
                wl,
            );
        }
        for _ in 0..4 {
            done.wait();
        }
        assert_eq!(count.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn borrow_executes_when_enabled_and_skips_when_disabled() {
        let entered = Arc::new(Semaphore::new(0));
        let gate = Arc::new(Semaphore::new(0));
        let ran = Arc::new(AtomicUsize::new(0));

        // Borrowing enabled: wait until single worker is confirmed blocked on gate,
        // then main thread borrows the queued task.
        let pool = FnPool::make_fifo(1, true);
        let entered_c = Arc::clone(&entered);
        let gate_c = Arc::clone(&gate);
        pool.add(
            Box::new(move || {
                entered_c.signal(1);
                gate_c.wait();
            }),
            0,
        );
        entered.wait();

        let ran_c = Arc::clone(&ran);
        pool.add(
            Box::new(move || {
                ran_c.fetch_add(1, Ordering::SeqCst);
            }),
            0,
        );
        assert!(pool.borrow());
        assert_eq!(ran.load(Ordering::SeqCst), 1);
        gate.signal(1);
        drop(pool);

        // Borrowing disabled: borrow returns false.
        let pool_no_borrow = FnPool::make_fifo(1, false);
        assert!(!pool_no_borrow.borrow());
    }

    #[test]
    fn unexecuted_tasks_are_dropped_on_pool_shutdown() {
        struct DropTracker(Arc<AtomicUsize>);
        impl Drop for DropTracker {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        impl WorkItem for DropTracker {
            fn execute(self) {
                // dropped at end of execute
            }
        }

        let dropped = Arc::new(AtomicUsize::new(0));
        let pool = ThreadPool::<DropTracker>::make_lifo(2, false);
        for _ in 0..50 {
            pool.add(DropTracker(Arc::clone(&dropped)), 0);
        }
        drop(pool);
        assert_eq!(dropped.load(Ordering::SeqCst), 50);
    }
}
