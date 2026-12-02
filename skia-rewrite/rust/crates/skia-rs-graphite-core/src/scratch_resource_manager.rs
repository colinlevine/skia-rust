//! Safe Rust port of `src/gpu/graphite/ScratchResourceManager.cpp` and
//! `src/gpu/graphite/ScratchResourceManager.h`.

use std::collections::{HashMap, HashSet};

/// Safe Rust mirror of `ProxyReadCountMap`.
#[derive(Default, Debug)]
pub struct ProxyReadCountMapState {
    counts: HashMap<usize, i32>,
}

impl ProxyReadCountMapState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn increment(&mut self, proxy: usize) {
        *self.counts.entry(proxy).or_insert(0) += 1;
    }

    pub fn decrement(&mut self, proxy: usize) -> bool {
        let count = self.counts.get_mut(&proxy).expect("decrement on missing proxy");
        debug_assert!(*count > 0);
        *count -= 1;
        *count == 0
    }

    pub fn get(&self, proxy: usize) -> i32 {
        self.counts.get(&proxy).copied().unwrap_or(0)
    }

    pub fn has_pending_reads(&self) -> bool {
        self.counts.values().any(|&c| c > 0)
    }
}

/// Safe Rust port of `ScratchResourceManager`'s aliasing set and scoped listener stack.
#[derive(Default, Debug)]
pub struct ScratchResourceManagerState {
    unavailable: HashSet<usize>,
    /// `None` marks a scope boundary (null pointer sentinel in C++); `Some(listener)` marks a
    /// `PendingUseListener*`.
    listener_stack: Vec<Option<usize>>,
}

impl ScratchResourceManagerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mark_unavailable(&mut self, texture_handle: usize) {
        let inserted = self.unavailable.insert(texture_handle);
        debug_assert!(inserted);
    }

    pub fn return_texture(&mut self, texture_handle: usize) {
        let removed = self.unavailable.remove(&texture_handle);
        debug_assert!(removed);
    }

    pub fn is_unavailable(&self, texture_handle: usize) -> bool {
        self.unavailable.contains(&texture_handle)
    }

    pub fn is_unavailable_empty(&self) -> bool {
        self.unavailable.is_empty()
    }

    pub fn push_scope(&mut self) {
        self.listener_stack.push(None);
    }

    /// Pops all unconsumed listeners in the current scope AND the scope boundary sentinel.
    /// Does NOT invoke listeners (exact match to `ScratchResourceManager::popScope`).
    pub fn pop_scope(&mut self) {
        debug_assert!(!self.listener_stack.is_empty());
        let mut n = 0usize;
        while n < self.listener_stack.len()
            && self.listener_stack[self.listener_stack.len() - 1 - n].is_some()
        {
            n += 1;
        }
        debug_assert!(
            n < self.listener_stack.len()
                && self.listener_stack[self.listener_stack.len() - 1 - n].is_none()
        );
        let new_len = self.listener_stack.len() - (n + 1);
        self.listener_stack.truncate(new_len);
    }

    /// Collects all listeners in the current scope in LIFO order (matching `fromBack(0), fromBack(1), ...`)
    /// without removing them yet. Call `pop_consumed_listeners(count)` after invoking them.
    pub fn peek_current_scope_listeners(&self) -> Vec<usize> {
        debug_assert!(!self.listener_stack.is_empty());
        let mut out = Vec::new();
        for item in self.listener_stack.iter().rev() {
            match *item {
                Some(listener) => out.push(listener),
                None => break,
            }
        }
        out
    }

    /// Removes `count` non-null listeners from the top of the current scope, preserving the `None`
    /// scope boundary sentinel (exact match to `ScratchResourceManager::notifyResourcesConsumed`).
    pub fn pop_consumed_listeners(&mut self, count: usize) {
        if count > 0 {
            let new_len = self.listener_stack.len() - count;
            debug_assert!(new_len > 0 && self.listener_stack[new_len - 1].is_none());
            self.listener_stack.truncate(new_len);
        }
    }

    pub fn mark_resource_in_use(&mut self, listener_handle: usize) {
        debug_assert!(!self.listener_stack.is_empty());
        self.listener_stack.push(Some(listener_handle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_stack_and_aliasing() {
        let mut mgr = ScratchResourceManagerState::new();
        mgr.mark_unavailable(100);
        assert!(mgr.is_unavailable(100));

        mgr.push_scope();
        mgr.mark_resource_in_use(1);
        mgr.mark_resource_in_use(2);

        // Nested scope isolates inner listeners from outer listeners
        mgr.push_scope();
        mgr.mark_resource_in_use(3);
        let inner = mgr.peek_current_scope_listeners();
        assert_eq!(inner, vec![3]);
        mgr.pop_consumed_listeners(inner.len());
        assert!(mgr.peek_current_scope_listeners().is_empty());
        mgr.pop_scope();

        // Outer listeners still intact in LIFO order
        let outer = mgr.peek_current_scope_listeners();
        assert_eq!(outer, vec![2, 1]);
        mgr.pop_consumed_listeners(outer.len());
        mgr.pop_scope();

        mgr.return_texture(100);
        assert!(mgr.is_unavailable_empty());
    }

    #[test]
    fn pop_scope_discards_unconsumed_listeners() {
        let mut mgr = ScratchResourceManagerState::new();
        mgr.push_scope();
        mgr.mark_resource_in_use(10);
        mgr.push_scope();
        mgr.mark_resource_in_use(20);
        mgr.mark_resource_in_use(21);
        mgr.pop_scope(); // drops 20, 21 without invoking
        assert_eq!(mgr.peek_current_scope_listeners(), vec![10]);
        mgr.pop_scope();
    }

    #[test]
    fn proxy_read_count_map() {
        let mut map = ProxyReadCountMapState::new();
        assert!(!map.has_pending_reads());
        assert_eq!(map.get(5), 0);
        map.increment(5);
        map.increment(5);
        assert!(map.has_pending_reads());
        assert_eq!(map.get(5), 2);
        assert!(!map.decrement(5));
        assert!(map.has_pending_reads());
        assert!(map.decrement(5));
        assert!(!map.has_pending_reads());
    }
}
