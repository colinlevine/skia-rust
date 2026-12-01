#![forbid(unsafe_code)]

//! Port of `src/text/gpu/StrikeCache.cpp`.
//!
//! Manages GPU text strike LRU eviction, memory & count budget accounting, and
//! purge target calculations.

use std::collections::HashMap;
use std::hash::Hash;

/// Matches `SK_DEFAULT_GPU_FONT_CACHE_COUNT_LIMIT`.
pub const DEFAULT_GPU_FONT_CACHE_COUNT_LIMIT: i32 = 2048;

/// Matches `SK_DEFAULT_GPU_FONT_CACHE_LIMIT`.
pub const DEFAULT_GPU_FONT_CACHE_LIMIT: usize = 2 * 1024 * 1024;

/// Computed purge targets for `StrikeCache::internalPurge`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StrikePurgePlan {
    pub bytes_needed: usize,
    pub count_needed: i32,
}

impl StrikePurgePlan {
    /// Returns true if no purging is needed.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.bytes_needed == 0 && self.count_needed == 0
    }

    /// Returns true if eviction should continue given `bytes_freed` and `count_freed`.
    #[inline]
    pub const fn should_continue(self, bytes_freed: usize, count_freed: i32) -> bool {
        bytes_freed < self.bytes_needed || count_freed < self.count_needed
    }
}

/// Mirrors the purge budget calculation in `StrikeCache::internalPurge(size_t minBytesNeeded)`.
#[inline]
pub const fn compute_purge_plan(
    total_memory_used: usize,
    cache_size_limit: usize,
    min_bytes_needed: usize,
    cache_count: i32,
    cache_count_limit: i32,
) -> StrikePurgePlan {
    let mut bytes_needed = if total_memory_used > cache_size_limit {
        total_memory_used - cache_size_limit
    } else {
        0
    };
    if min_bytes_needed > bytes_needed {
        bytes_needed = min_bytes_needed;
    }
    if bytes_needed > 0 {
        let quarter = total_memory_used >> 2;
        if quarter > bytes_needed {
            bytes_needed = quarter;
        }
    }

    let mut count_needed = 0;
    if cache_count > cache_count_limit {
        count_needed = cache_count - cache_count_limit;
        let quarter = cache_count >> 2;
        if quarter > count_needed {
            count_needed = quarter;
        }
    }

    StrikePurgePlan {
        bytes_needed,
        count_needed,
    }
}

/// Entry node in `StrikeLruCache`.
#[derive(Debug)]
struct StrikeNode<K, V> {
    key: K,
    value: V,
    memory_used: usize,
    prev: Option<usize>,
    next: Option<usize>,
    removed: bool,
}

/// Pure safe Rust LRU strike cache mirroring `sktext::gpu::StrikeCache`.
#[derive(Debug)]
pub struct StrikeLruCache<K, V> {
    nodes: Vec<Option<StrikeNode<K, V>>>,
    free_list: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
    index: HashMap<K, usize>,
    cache_size_limit: usize,
    total_memory_used: usize,
    cache_count_limit: i32,
    cache_count: i32,
}

impl<K: Eq + Hash + Clone, V> Default for StrikeLruCache<K, V> {
    fn default() -> Self {
        Self::new(
            DEFAULT_GPU_FONT_CACHE_LIMIT,
            DEFAULT_GPU_FONT_CACHE_COUNT_LIMIT,
        )
    }
}

impl<K: Eq + Hash + Clone, V> StrikeLruCache<K, V> {
    pub fn new(cache_size_limit: usize, cache_count_limit: i32) -> Self {
        Self {
            nodes: Vec::new(),
            free_list: Vec::new(),
            head: None,
            tail: None,
            index: HashMap::new(),
            cache_size_limit,
            total_memory_used: 0,
            cache_count_limit,
            cache_count: 0,
        }
    }

    #[inline]
    pub fn total_memory_used(&self) -> usize {
        self.total_memory_used
    }

    #[inline]
    pub fn cache_count(&self) -> i32 {
        self.cache_count
    }

    pub fn find(&self, key: &K) -> Option<&V> {
        let &slot = self.index.get(key)?;
        self.nodes[slot].as_ref().map(|n| &n.value)
    }

    pub fn add_memory_used(&mut self, key: &K, bytes: usize) {
        if let Some(&slot) = self.index.get(key) {
            if let Some(node) = self.nodes[slot].as_mut() {
                node.memory_used += bytes;
                if !node.removed {
                    self.total_memory_used += bytes;
                }
            }
        }
    }

    /// Mirrors `TextStrikeBase::Add` (`internalAttachToHead` + `internalPurge`).
    pub fn add(&mut self, key: K, value: V, initial_memory_used: usize) -> usize {
        self.attach_to_head(key, value, initial_memory_used);
        self.purge(0)
    }

    pub fn attach_to_head(&mut self, key: K, value: V, initial_memory_used: usize) {
        debug_assert!(!self.index.contains_key(&key));
        let slot = if let Some(reuse) = self.free_list.pop() {
            reuse
        } else {
            self.nodes.push(None);
            self.nodes.len() - 1
        };

        let old_head = self.head;
        let node = StrikeNode {
            key: key.clone(),
            value,
            memory_used: initial_memory_used,
            prev: None,
            next: old_head,
            removed: false,
        };
        self.nodes[slot] = Some(node);
        self.index.insert(key, slot);

        if let Some(h) = old_head {
            if let Some(head_node) = self.nodes[h].as_mut() {
                head_node.prev = Some(slot);
            }
        }
        if self.tail.is_none() {
            self.tail = Some(slot);
        }
        self.head = Some(slot);
        self.cache_count += 1;
        self.total_memory_used += initial_memory_used;
    }

    fn remove_slot(&mut self, slot: usize) -> Option<V> {
        let node = self.nodes[slot].take()?;
        self.cache_count -= 1;
        self.total_memory_used -= node.memory_used;

        if let Some(prev) = node.prev {
            if let Some(prev_node) = self.nodes[prev].as_mut() {
                prev_node.next = node.next;
            }
        } else {
            self.head = node.next;
        }

        if let Some(next) = node.next {
            if let Some(next_node) = self.nodes[next].as_mut() {
                next_node.prev = node.prev;
            }
        } else {
            self.tail = node.prev;
        }

        self.index.remove(&node.key);
        self.free_list.push(slot);
        Some(node.value)
    }

    /// Mirrors `StrikeCache::internalPurge(size_t minBytesNeeded)`.
    pub fn purge(&mut self, min_bytes_needed: usize) -> usize {
        let plan = compute_purge_plan(
            self.total_memory_used,
            self.cache_size_limit,
            min_bytes_needed,
            self.cache_count,
            self.cache_count_limit,
        );
        if plan.is_empty() {
            return 0;
        }

        let mut bytes_freed = 0usize;
        let mut count_freed = 0i32;

        let mut cursor = self.tail;
        while let Some(slot) = cursor {
            if !plan.should_continue(bytes_freed, count_freed) {
                break;
            }
            let (prev, mem) = match self.nodes[slot].as_ref() {
                Some(n) => (n.prev, n.memory_used),
                None => break,
            };
            bytes_freed += mem;
            count_freed += 1;
            self.remove_slot(slot);
            cursor = prev;
        }

        debug_assert!(self.validate());
        bytes_freed
    }

    /// Mirrors `StrikeCache::freeAll()`.
    pub fn free_all(&mut self) {
        let total = self.total_memory_used;
        self.purge(total);
    }

    /// Mirrors `StrikeCache::validate()`.
    pub fn validate(&self) -> bool {
        let mut computed_bytes = 0usize;
        let mut computed_count = 0i32;
        let mut cur = self.head;
        while let Some(slot) = cur {
            let Some(node) = self.nodes[slot].as_ref() else {
                return false;
            };
            if self.index.get(&node.key) != Some(&slot) {
                return false;
            }
            computed_bytes += node.memory_used;
            computed_count += 1;
            cur = node.next;
        }
        computed_count == self.cache_count && computed_bytes == self.total_memory_used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purge_plan_enforces_quarter_minimum() {
        // Slightly over budget: 1010 vs 1000 -> overage 10, quarter is 252 -> bytes_needed = 252.
        let plan = compute_purge_plan(1010, 1000, 0, 5, 100);
        assert_eq!(plan.bytes_needed, 252);
        assert_eq!(plan.count_needed, 0);

        // Count limit exceeded: 21 vs 20 -> overage 1, quarter is 5 -> count_needed = 5.
        let plan2 = compute_purge_plan(500, 1000, 0, 21, 20);
        assert_eq!(plan2.bytes_needed, 0);
        assert_eq!(plan2.count_needed, 5);

        // Under limits and min_bytes_needed == 0 -> empty plan.
        assert!(compute_purge_plan(500, 1000, 0, 5, 20).is_empty());
    }

    #[test]
    fn lru_evicts_oldest_first_and_validates() {
        let mut cache = StrikeLruCache::new(300, 10);
        cache.add(1u32, "a", 100);
        cache.add(2u32, "b", 100);
        cache.add(3u32, "c", 100);
        assert_eq!(cache.total_memory_used(), 300);
        assert_eq!(cache.cache_count(), 3);
        assert!(cache.validate());

        // Adding 4th exceeds 300 -> evicts oldest (key 1, 100 bytes; quarter of 400 = 100)
        let freed = cache.add(4u32, "d", 100);
        assert_eq!(freed, 100);
        assert_eq!(cache.find(&1), None);
        assert_eq!(cache.find(&4), Some(&"d"));
        assert!(cache.validate());

        cache.free_all();
        assert_eq!(cache.cache_count(), 0);
        assert_eq!(cache.total_memory_used(), 0);
        assert!(cache.validate());
    }
}
