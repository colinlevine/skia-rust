//! Task group synchronization matching `src/core/SkTaskGroup.cpp`.

use crate::executor::ThreadPool;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

/// Increments the pending task counter before submitting work (Relaxed ordering).
#[inline]
pub fn begin(pending: &AtomicI32) {
    pending.fetch_add(1, Ordering::Relaxed);
}

/// Decrements the pending task counter upon work completion (Release ordering).
#[inline]
pub fn finish(pending: &AtomicI32) {
    pending.fetch_add(-1, Ordering::Release);
}

/// Returns `true` when all submitted tasks have completed (Acquire ordering).
#[inline]
pub fn is_done(pending: &AtomicI32) -> bool {
    pending.load(Ordering::Acquire) == 0
}

/// Actively helps the executor via `borrow` until `is_done(pending)` becomes `true`.
#[inline]
pub fn wait_with_borrow<F: FnMut()>(pending: &AtomicI32, mut borrow: F) {
    while !is_done(pending) {
        borrow();
    }
}

/// Pure-Rust `TaskGroup` matching `SkTaskGroup`.
pub struct TaskGroup<'a> {
    pending: Arc<AtomicI32>,
    pool: &'a ThreadPool<Box<dyn FnOnce() + Send + 'static>>,
}

impl<'a> TaskGroup<'a> {
    pub fn new(pool: &'a ThreadPool<Box<dyn FnOnce() + Send + 'static>>) -> Self {
        Self {
            pending: Arc::new(AtomicI32::new(0)),
            pool,
        }
    }

    pub fn add<F>(&self, work: F, work_list: i32)
    where
        F: FnOnce() + Send + 'static,
    {
        begin(&self.pending);
        let pending = Arc::clone(&self.pending);
        self.pool.add(
            Box::new(move || {
                work();
                finish(&pending);
            }),
            work_list,
        );
    }

    pub fn done(&self) -> bool {
        is_done(&self.pending)
    }

    pub fn wait(&self) {
        wait_with_borrow(&self.pending, || {
            self.pool.borrow();
        });
    }
}

impl Drop for TaskGroup<'_> {
    fn drop(&mut self) {
        self.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn task_group_executes_and_waits_and_reuses() {
        let pool = ThreadPool::<Box<dyn FnOnce() + Send + 'static>>::make_fifo(4, true);
        let group = TaskGroup::new(&pool);
        assert!(group.done());

        let sum = Arc::new(AtomicUsize::new(0));
        for i in 1..=100usize {
            let sum = Arc::clone(&sum);
            group.add(
                move || {
                    sum.fetch_add(i, Ordering::Relaxed);
                },
                0,
            );
        }
        group.wait();
        assert!(group.done());
        assert_eq!(sum.load(Ordering::SeqCst), 5050);

        // Reuse the same TaskGroup after wait().
        for _ in 0..50 {
            let sum = Arc::clone(&sum);
            group.add(
                move || {
                    sum.fetch_add(1, Ordering::Relaxed);
                },
                0,
            );
        }
        group.wait();
        assert!(group.done());
        assert_eq!(sum.load(Ordering::SeqCst), 5100);
    }

    #[test]
    fn nested_task_groups_on_single_thread_do_not_deadlock() {
        // Because wait() actively borrows work, nested TaskGroups on a 1-thread pool never deadlock.
        let pool = Arc::new(ThreadPool::<Box<dyn FnOnce() + Send + 'static>>::make_lifo(
            1, true,
        ));
        let completed = Arc::new(AtomicUsize::new(0));

        let outer = TaskGroup::new(&pool);
        for _ in 0..8 {
            let pool_c = Arc::clone(&pool);
            let completed_c = Arc::clone(&completed);
            outer.add(
                move || {
                    let inner = TaskGroup::new(&pool_c);
                    for _ in 0..4 {
                        let completed_cc = Arc::clone(&completed_c);
                        inner.add(
                            move || {
                                completed_cc.fetch_add(1, Ordering::Relaxed);
                            },
                            0,
                        );
                    }
                    inner.wait();
                },
                0,
            );
        }
        outer.wait();
        assert_eq!(completed.load(Ordering::SeqCst), 32);
    }

    #[test]
    fn task_group_wait_with_borrowing_disabled_and_empty_queue_polls() {
        // Exercises `borrow()` returning false repeatedly while workers finish tasks
        // (both 1-thread and 4-thread pools, with borrowing disabled and enabled).
        for (threads, allow_borrowing) in [(1, false), (4, false), (1, true), (4, true)] {
            let pool =
                ThreadPool::<Box<dyn FnOnce() + Send + 'static>>::make_fifo(threads, allow_borrowing);
            let group = TaskGroup::new(&pool);
            let done_count = Arc::new(AtomicUsize::new(0));
            for _ in 0..32 {
                let done_c = Arc::clone(&done_count);
                group.add(
                    move || {
                        // Brief work so caller's `wait()` loop polls `borrow()` on an empty queue.
                        for _ in 0..64 {
                            core::hint::spin_loop();
                        }
                        done_c.fetch_add(1, Ordering::Relaxed);
                    },
                    0,
                );
            }
            group.wait();
            assert!(group.done());
            assert_eq!(done_count.load(Ordering::SeqCst), 32);
        }
    }
}
