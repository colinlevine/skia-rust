//! ID change listener compaction and notification matching `src/core/SkIDChangeListener.cpp`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Swap-removes every index in `0..len` for which `should_deregister(i)` returns `true`.
///
/// Mirrors `SkIDChangeListener::List::add()` stale-listener compaction using `removeShuffle`:
/// when element `i` is removed, the last element is swapped into `i` and re-checked.
/// Returns the new length after pruning.
pub fn prune_deregistered_shuffle<FCheck, FSwapRemove>(
    mut len: usize,
    mut should_deregister: FCheck,
    mut swap_remove: FSwapRemove,
) -> usize
where
    FCheck: FnMut(usize) -> bool,
    FSwapRemove: FnMut(usize),
{
    let mut i = 0;
    while i < len {
        if should_deregister(i) {
            swap_remove(i);
            len -= 1;
        } else {
            i += 1;
        }
    }
    len
}

/// Visits `0..len` in order and invokes `notify(i)` for every entry where
/// `!should_deregister(i)`. Returns the number of notified listeners.
pub fn dispatch_changed<FCheck, FNotify>(
    len: usize,
    mut should_deregister: FCheck,
    mut notify: FNotify,
) -> usize
where
    FCheck: FnMut(usize) -> bool,
    FNotify: FnMut(usize),
{
    let mut notified = 0;
    for i in 0..len {
        if !should_deregister(i) {
            notify(i);
            notified += 1;
        }
    }
    notified
}

/// Trait representing an ID change listener matching `SkIDChangeListener`.
pub trait IdChangeListener: Send + Sync {
    fn changed(&self);
    fn mark_should_deregister(&self);
    fn should_deregister(&self) -> bool;
}

/// Base flag helper matching `SkIDChangeListener`'s atomic deregistration bit.
#[derive(Debug, Default)]
pub struct DeregisterFlag {
    should_deregister: AtomicBool,
}

impl DeregisterFlag {
    pub const fn new() -> Self {
        Self {
            should_deregister: AtomicBool::new(false),
        }
    }

    #[inline]
    pub fn mark_should_deregister(&self) {
        self.should_deregister.store(true, Ordering::Relaxed);
    }

    #[inline]
    pub fn should_deregister(&self) -> bool {
        self.should_deregister.load(Ordering::Acquire)
    }
}

/// Thread-safe listener list matching `SkIDChangeListener::List`.
///
/// On `Drop`, calls `changed()` on all listeners that have not been marked for deregistration.
pub struct IdChangeListenerList<L: IdChangeListener> {
    listeners: Mutex<Vec<L>>,
}

impl<L: IdChangeListener> IdChangeListenerList<L> {
    pub fn new() -> Self {
        Self {
            listeners: Mutex::new(Vec::new()),
        }
    }

    fn lock_listeners(&self) -> std::sync::MutexGuard<'_, Vec<L>> {
        match self.listeners.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    /// Adds a listener after pruning any previously deregistered listeners using swap-remove.
    pub fn add(&self, listener: L) {
        debug_assert!(!listener.should_deregister());
        let mut list = self.lock_listeners();
        let mut i = 0;
        while i < list.len() {
            if list[i].should_deregister() {
                list.swap_remove(i);
            } else {
                i += 1;
            }
        }
        list.push(listener);
    }

    /// Returns the number of registered listeners (including deregistered ones not yet pruned).
    pub fn count(&self) -> usize {
        self.lock_listeners().len()
    }

    /// Calls `changed()` on all non-deregistered listeners and clears the list.
    pub fn changed(&self) {
        let mut list = self.lock_listeners();
        for listener in list.iter() {
            if !listener.should_deregister() {
                listener.changed();
            }
        }
        list.clear();
    }

    /// Clears the list without calling `changed()` on any listeners.
    pub fn reset(&self) {
        self.lock_listeners().clear();
    }
}

impl<L: IdChangeListener> Default for IdChangeListenerList<L> {
    fn default() -> Self {
        Self::new()
    }
}

impl<L: IdChangeListener> Drop for IdChangeListenerList<L> {
    fn drop(&mut self) {
        let list = self.lock_listeners();
        for listener in list.iter() {
            if !listener.should_deregister() {
                listener.changed();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    struct TestListener {
        flag: DeregisterFlag,
        calls: Arc<AtomicUsize>,
    }

    impl TestListener {
        fn new(calls: Arc<AtomicUsize>) -> Arc<Self> {
            Arc::new(Self {
                flag: DeregisterFlag::new(),
                calls,
            })
        }
    }

    impl IdChangeListener for Arc<TestListener> {
        fn changed(&self) {
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
        fn mark_should_deregister(&self) {
            self.flag.mark_should_deregister();
        }
        fn should_deregister(&self) -> bool {
            self.flag.should_deregister()
        }
    }

    #[test]
    fn prune_shuffle_handles_consecutive_and_trailing_deregistered() {
        let items = std::cell::RefCell::new(vec![
            (0, true),
            (1, true),
            (2, false),
            (3, true),
            (4, false),
            (5, true),
        ]);
        let initial_len = items.borrow().len();
        let new_len = prune_deregistered_shuffle(
            initial_len,
            |i| items.borrow()[i].1,
            |i| {
                items.borrow_mut().swap_remove(i);
            },
        );
        let items = items.into_inner();
        assert_eq!(new_len, 2);
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|&(_, dereg)| !dereg));
        let mut ids: Vec<i32> = items.iter().map(|&(id, _)| id).collect();
        ids.sort();
        assert_eq!(ids, vec![2, 4]);
    }

    #[test]
    fn list_add_prunes_deregistered_and_changed_notifies_live() {
        let c1 = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::new(AtomicUsize::new(0));
        let c3 = Arc::new(AtomicUsize::new(0));

        let l1 = TestListener::new(Arc::clone(&c1));
        let l2 = TestListener::new(Arc::clone(&c2));
        let l3 = TestListener::new(Arc::clone(&c3));

        let list = IdChangeListenerList::new();
        list.add(Arc::clone(&l1));
        list.add(Arc::clone(&l2));
        assert_eq!(list.count(), 2);

        l1.mark_should_deregister();
        // count() still includes deregistered listener until add()/changed()/reset().
        assert_eq!(list.count(), 2);

        // Adding l3 prunes l1.
        list.add(Arc::clone(&l3));
        assert_eq!(list.count(), 2);

        list.changed();
        assert_eq!(list.count(), 0);
        assert_eq!(c1.load(Ordering::SeqCst), 0);
        assert_eq!(c2.load(Ordering::SeqCst), 1);
        assert_eq!(c3.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn list_drop_notifies_and_reset_suppresses() {
        let c_drop = Arc::new(AtomicUsize::new(0));
        let c_dereg = Arc::new(AtomicUsize::new(0));
        {
            let list = IdChangeListenerList::new();
            let l1 = TestListener::new(Arc::clone(&c_drop));
            let l2 = TestListener::new(Arc::clone(&c_dereg));
            list.add(l1);
            list.add(Arc::clone(&l2));
            l2.mark_should_deregister();
        }
        assert_eq!(c_drop.load(Ordering::SeqCst), 1);
        assert_eq!(c_dereg.load(Ordering::SeqCst), 0);

        let c_reset = Arc::new(AtomicUsize::new(0));
        {
            let list = IdChangeListenerList::new();
            list.add(TestListener::new(Arc::clone(&c_reset)));
            list.reset();
            assert_eq!(list.count(), 0);
        }
        assert_eq!(c_reset.load(Ordering::SeqCst), 0);
    }
}
