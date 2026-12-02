//! Safe Rust port of `src/gpu/graphite/ResourceCache.cpp` and `src/gpu/graphite/ResourceCache.h`.

use std::collections::{HashMap, HashSet};

use crate::types::Shareable;

/// Reserved maximum use token assigned to zero-sized resources so they sit at the back of the
/// purgeable min-heap and are never evicted for budget pressure.
pub const MAX_USE_TOKEN: u32 = 0xFFFF_FFFF;

/// Raw key words (`[hash, domain|(count<<16), data...]`) matching `GraphiteResourceKey`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyWords(pub Vec<u32>);

impl KeyWords {
    pub fn from_raw(words: &[u32]) -> Self {
        Self(words.to_vec())
    }
}

/// Per-resource bookkeeping entry owned by [`ResourceCacheState`].
#[derive(Clone, Debug)]
pub struct CachedResourceEntry {
    pub handle: usize,
    pub key: KeyWords,
    pub gpu_memory_size: usize,
    pub is_protected: bool,
    pub budgeted: bool,
    pub shareable: Shareable,
    pub available_for_reuse: bool,
    pub last_use_token: u32,
    pub last_access_ns: u64,
    pub in_purgeable_queue: bool,
    pub array_index: usize,
}

/// Snapshot of cache counters synced back to C++ `ResourceCache`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceCacheCounters {
    pub max_bytes: usize,
    pub budgeted_bytes: usize,
    pub purgeable_bytes: usize,
    pub use_token: u32,
    pub resource_count: usize,
    pub findable_count: usize,
    pub purgeable_count: usize,
    pub nonpurgeable_count: usize,
}

/// Result of `ResourceCacheState::find_and_ref_resource`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FindResourceResult {
    pub found: bool,
    pub handle: usize,
    pub removed_from_map: bool,
    pub budget_changed_to_no: bool,
    pub moved_out_of_purgeable: bool,
    pub new_shareable: Shareable,
    pub new_use_token: u32,
    pub gpu_memory_size: usize,
    pub is_protected: bool,
}

/// Result of `ResourceCacheState::process_returned_resource`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ReturnedResourceResult {
    pub shareable_reset_to_no: bool,
    pub added_to_map: bool,
    pub budget_changed_to_yes: bool,
    pub old_gpu_memory_size: usize,
    pub new_gpu_memory_size: usize,
    pub size_changed: bool,
    pub budgeted_now: bool,
    pub is_protected: bool,
    pub new_use_token: u32,
    pub moved_to_purgeable: bool,
    pub purged_immediately: bool,
}

/// Single purged entry returned by `purge_as_needed`, `purge_resources`, or `shutdown`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PurgedResourceInfo {
    pub handle: usize,
    pub gpu_memory_size: usize,
    pub is_protected: bool,
    pub was_in_purgeable_queue: bool,
    pub was_unbudgeted: bool,
}

/// Complete safe Rust implementation of Graphite's `ResourceCache` state machine:
/// - LRU min-heap (`purgeable_queue`) ordered by `last_use_token` with O(log n) arbitrary removal
/// - O(1) swap-remove `nonpurgeable_resources` array
/// - Key multi-map (`resource_map`) supporting `Shareable::{No, Scratch, Yes}` + unavailable sets
/// - Exact `MAX_USE_TOKEN` (0xFFFFFFFF) wraparound re-indexing merge pass
/// - Budget tracking (`budgeted_bytes`, `purgeable_bytes`, `overbudget()`)
pub struct ResourceCacheState {
    entries: HashMap<usize, CachedResourceEntry>,
    purgeable_queue: Vec<usize>,
    nonpurgeable_resources: Vec<usize>,
    resource_map: HashMap<KeyWords, Vec<usize>>,
    findable_count: usize,

    max_bytes: usize,
    budgeted_bytes: usize,
    purgeable_bytes: usize,
    use_token: u32,
}

impl ResourceCacheState {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            purgeable_queue: Vec::new(),
            nonpurgeable_resources: Vec::new(),
            resource_map: HashMap::new(),
            findable_count: 0,
            max_bytes,
            budgeted_bytes: 0,
            purgeable_bytes: 0,
            use_token: 0,
        }
    }

    #[inline]
    pub fn counters(&self) -> ResourceCacheCounters {
        ResourceCacheCounters {
            max_bytes: self.max_bytes,
            budgeted_bytes: self.budgeted_bytes,
            purgeable_bytes: self.purgeable_bytes,
            use_token: self.use_token,
            resource_count: self.purgeable_queue.len() + self.nonpurgeable_resources.len(),
            findable_count: self.findable_count,
            purgeable_count: self.purgeable_queue.len(),
            nonpurgeable_count: self.nonpurgeable_resources.len(),
        }
    }

    #[inline]
    pub fn overbudget(&self) -> bool {
        self.budgeted_bytes > self.max_bytes
    }

    #[inline]
    pub fn set_max_budget(&mut self, max_bytes: usize) {
        self.max_bytes = max_bytes;
    }

    #[inline]
    pub fn top_of_purgeable_queue(&self) -> Option<usize> {
        self.purgeable_queue.first().copied()
    }

    #[inline]
    pub fn in_purgeable_queue(&self, handle: usize) -> bool {
        self.entries
            .get(&handle)
            .is_some_and(|e| e.in_purgeable_queue)
    }

    #[inline]
    pub fn update_access_time(&mut self, handle: usize, now_ns: u64) {
        if let Some(entry) = self.entries.get_mut(&handle) {
            entry.last_access_ns = now_ns;
        }
    }

    #[inline]
    pub fn get_entry(&self, handle: usize) -> Option<&CachedResourceEntry> {
        self.entries.get(&handle)
    }

    // ------------------------------------------------------------------------
    // Internal heap & array maintenance
    // ------------------------------------------------------------------------

    #[inline]
    fn token_of(&self, handle: usize) -> u32 {
        self.entries[&handle].last_use_token
    }

    fn heap_sift_up(&mut self, mut idx: usize) {
        while idx > 0 {
            let parent = (idx - 1) >> 1;
            let cur_h = self.purgeable_queue[idx];
            let par_h = self.purgeable_queue[parent];
            if self.token_of(cur_h) < self.token_of(par_h) {
                self.purgeable_queue.swap(idx, parent);
                self.entries.get_mut(&cur_h).unwrap().array_index = parent;
                self.entries.get_mut(&par_h).unwrap().array_index = idx;
                idx = parent;
            } else {
                break;
            }
        }
    }

    fn heap_sift_down(&mut self, mut idx: usize) {
        let len = self.purgeable_queue.len();
        loop {
            let left = (idx << 1) + 1;
            if left >= len {
                break;
            }
            let right = left + 1;
            let mut smallest = left;
            if right < len
                && self.token_of(self.purgeable_queue[right])
                    < self.token_of(self.purgeable_queue[left])
            {
                smallest = right;
            }
            let cur_h = self.purgeable_queue[idx];
            let sm_h = self.purgeable_queue[smallest];
            if self.token_of(sm_h) < self.token_of(cur_h) {
                self.purgeable_queue.swap(idx, smallest);
                self.entries.get_mut(&sm_h).unwrap().array_index = idx;
                self.entries.get_mut(&cur_h).unwrap().array_index = smallest;
                idx = smallest;
            } else {
                break;
            }
        }
    }

    fn insert_into_purgeable_queue(&mut self, handle: usize) {
        let idx = self.purgeable_queue.len();
        self.purgeable_queue.push(handle);
        let size = {
            let entry = self.entries.get_mut(&handle).unwrap();
            entry.in_purgeable_queue = true;
            entry.array_index = idx;
            entry.gpu_memory_size
        };
        self.purgeable_bytes += size;
        self.heap_sift_up(idx);
    }

    fn remove_from_purgeable_queue(&mut self, handle: usize) {
        let (idx, size) = {
            let entry = self.entries.get_mut(&handle).unwrap();
            debug_assert!(entry.in_purgeable_queue);
            entry.in_purgeable_queue = false;
            (entry.array_index, entry.gpu_memory_size)
        };
        self.purgeable_bytes -= size;

        let last_idx = self.purgeable_queue.len() - 1;
        if idx == last_idx {
            self.purgeable_queue.pop();
        } else {
            let last_h = self.purgeable_queue.pop().unwrap();
            self.purgeable_queue[idx] = last_h;
            self.entries.get_mut(&last_h).unwrap().array_index = idx;
            // Re-establish heap invariant either upwards or downwards.
            if idx > 0
                && self.token_of(last_h) < self.token_of(self.purgeable_queue[(idx - 1) >> 1])
            {
                self.heap_sift_up(idx);
            } else {
                self.heap_sift_down(idx);
            }
        }
    }

    fn pop_purgeable_top(&mut self) -> Option<usize> {
        let top = *self.purgeable_queue.first()?;
        self.remove_from_purgeable_queue(top);
        Some(top)
    }

    fn add_to_nonpurgeable_array(&mut self, handle: usize) {
        let idx = self.nonpurgeable_resources.len();
        self.nonpurgeable_resources.push(handle);
        let entry = self.entries.get_mut(&handle).unwrap();
        entry.in_purgeable_queue = false;
        entry.array_index = idx;
    }

    fn remove_from_nonpurgeable_array(&mut self, handle: usize) {
        let idx = {
            let entry = self.entries.get(&handle).unwrap();
            debug_assert!(!entry.in_purgeable_queue);
            entry.array_index
        };
        let tail = self.nonpurgeable_resources.pop().unwrap();
        if idx < self.nonpurgeable_resources.len() {
            self.nonpurgeable_resources[idx] = tail;
            self.entries.get_mut(&tail).unwrap().array_index = idx;
        }
    }

    fn add_to_resource_map(&mut self, handle: usize) {
        let key = {
            let entry = self.entries.get_mut(&handle).unwrap();
            debug_assert!(!entry.available_for_reuse);
            entry.available_for_reuse = true;
            entry.key.clone()
        };
        self.resource_map.entry(key).or_default().push(handle);
        self.findable_count += 1;
    }

    fn remove_from_resource_map(&mut self, handle: usize) {
        let key = {
            let entry = self.entries.get_mut(&handle).unwrap();
            debug_assert!(entry.available_for_reuse);
            entry.available_for_reuse = false;
            entry.key.clone()
        };
        if let Some(bucket) = self.resource_map.get_mut(&key) {
            if let Some(pos) = bucket.iter().position(|&h| h == handle) {
                bucket.swap_remove(pos);
                self.findable_count -= 1;
            }
            if bucket.is_empty() {
                self.resource_map.remove(&key);
            }
        }
    }

    #[inline]
    fn assign_use_token_for_size(gpu_memory_size: usize, token: u32) -> u32 {
        if gpu_memory_size == 0 {
            MAX_USE_TOKEN
        } else {
            token
        }
    }

    /// Exact port of `ResourceCache::getNextUseToken()` including `MAX_USE_TOKEN` wraparound!
    /// Returns `(token, wrapped_updates)` where `wrapped_updates` is non-empty only on wraparound
    /// and contains `(handle, new_token)` pairs so C++ can sync `fLastUseToken`.
    pub fn next_use_token(&mut self) -> (u32, Vec<(usize, u32)>) {
        let mut wrapped_updates = Vec::new();
        if self.use_token == MAX_USE_TOKEN {
            self.use_token = 0;
            let count = self.purgeable_queue.len() + self.nonpurgeable_resources.len();
            if count > 0 {
                // Pop all purgeable resources in ascending token order.
                let mut sorted_purgeable = Vec::with_capacity(self.purgeable_queue.len());
                let saved_purgeable_bytes = self.purgeable_bytes;
                while let Some(h) = self.pop_purgeable_top() {
                    sorted_purgeable.push(h);
                }

                // Sort nonpurgeable resources by last_use_token ascending.
                let entries_ref = &self.entries;
                self.nonpurgeable_resources
                    .sort_by_key(|h| entries_ref[h].last_use_token);

                // Merge both sorted lists and assign sequential tokens starting from 0.
                let mut curr_p = 0usize;
                let mut curr_np = 0usize;
                while curr_p < sorted_purgeable.len() && curr_np < self.nonpurgeable_resources.len()
                {
                    let h_p = sorted_purgeable[curr_p];
                    let h_np = self.nonpurgeable_resources[curr_np];
                    let ts_p = self.entries[&h_p].last_use_token;
                    let ts_np = self.entries[&h_np].last_use_token;
                    let new_tok = self.use_token;
                    self.use_token += 1;
                    if ts_p < ts_np {
                        let e = self.entries.get_mut(&h_p).unwrap();
                        e.last_use_token =
                            Self::assign_use_token_for_size(e.gpu_memory_size, new_tok);
                        wrapped_updates.push((h_p, e.last_use_token));
                        curr_p += 1;
                    } else {
                        let e = self.entries.get_mut(&h_np).unwrap();
                        e.array_index = curr_np;
                        e.last_use_token =
                            Self::assign_use_token_for_size(e.gpu_memory_size, new_tok);
                        wrapped_updates.push((h_np, e.last_use_token));
                        curr_np += 1;
                    }
                }
                while curr_p < sorted_purgeable.len() {
                    let h_p = sorted_purgeable[curr_p];
                    let new_tok = self.use_token;
                    self.use_token += 1;
                    let e = self.entries.get_mut(&h_p).unwrap();
                    e.last_use_token = Self::assign_use_token_for_size(e.gpu_memory_size, new_tok);
                    wrapped_updates.push((h_p, e.last_use_token));
                    curr_p += 1;
                }
                while curr_np < self.nonpurgeable_resources.len() {
                    let h_np = self.nonpurgeable_resources[curr_np];
                    let new_tok = self.use_token;
                    self.use_token += 1;
                    let e = self.entries.get_mut(&h_np).unwrap();
                    e.array_index = curr_np;
                    e.last_use_token = Self::assign_use_token_for_size(e.gpu_memory_size, new_tok);
                    wrapped_updates.push((h_np, e.last_use_token));
                    curr_np += 1;
                }

                // Rebuild purgeable heap.
                for h in sorted_purgeable {
                    self.insert_into_purgeable_queue(h);
                }
                debug_assert_eq!(self.purgeable_bytes, saved_purgeable_bytes);
                debug_assert_eq!(self.use_token, count as u32);
            }
        }
        let tok = self.use_token;
        self.use_token += 1;
        (tok, wrapped_updates)
    }

    // ------------------------------------------------------------------------
    // Public cache operations
    // ------------------------------------------------------------------------

    /// Exact port of `ResourceCache::insertResource` state transition.
    /// Returns `(assigned_use_token, wrapped_updates)`.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_resource(
        &mut self,
        handle: usize,
        key: KeyWords,
        gpu_memory_size: usize,
        is_protected: bool,
        budgeted: bool,
        shareable: Shareable,
        now_ns: u64,
    ) -> (u32, Vec<(usize, u32)>) {
        debug_assert!(!self.entries.contains_key(&handle));
        debug_assert!(shareable == Shareable::No || budgeted);

        let (raw_token, wrapped_updates) = self.next_use_token();
        let assigned_token = Self::assign_use_token_for_size(gpu_memory_size, raw_token);

        let entry = CachedResourceEntry {
            handle,
            key,
            gpu_memory_size,
            is_protected,
            budgeted,
            shareable,
            available_for_reuse: false,
            last_use_token: assigned_token,
            last_access_ns: now_ns,
            in_purgeable_queue: false,
            array_index: 0,
        };
        self.entries.insert(handle, entry);
        self.add_to_nonpurgeable_array(handle);

        if shareable != Shareable::No {
            self.add_to_resource_map(handle);
        }
        if budgeted {
            self.budgeted_bytes += gpu_memory_size;
        }
        (assigned_token, wrapped_updates)
    }

    /// Exact port of `ResourceCache::findAndRefResource` state transition.
    pub fn find_and_ref_resource(
        &mut self,
        key: &KeyWords,
        budgeted: bool,
        shareable: Shareable,
        unavailable: Option<&HashSet<usize>>,
    ) -> (FindResourceResult, Vec<(usize, u32)>) {
        debug_assert!(shareable == Shareable::No || budgeted);
        debug_assert!(shareable != Shareable::Scratch || unavailable.is_some());

        // Find matching handle in resource_map.
        let found_handle = self.resource_map.get(key).and_then(|bucket| {
            // Iterate in reverse (most recently added first, mirroring SkTMultiMap's front-insert)
            // or forward; either is valid, reverse mirrors SkTMultiMap LIFO behavior closely.
            bucket.iter().rev().copied().find(|&h| {
                let r = &self.entries[&h];
                (r.shareable == Shareable::No || r.shareable == shareable)
                    && (shareable != Shareable::Scratch
                        || !unavailable.is_some_and(|u| u.contains(&h)))
            })
        });

        let Some(handle) = found_handle else {
            return (FindResourceResult::default(), Vec::new());
        };

        let mut res = FindResourceResult {
            found: true,
            handle,
            gpu_memory_size: self.entries[&handle].gpu_memory_size,
            is_protected: self.entries[&handle].is_protected,
            new_shareable: shareable,
            ..Default::default()
        };

        if shareable == Shareable::No {
            debug_assert_eq!(self.entries[&handle].shareable, Shareable::No);
            self.remove_from_resource_map(handle);
            res.removed_from_map = true;
            if !budgeted {
                let entry = self.entries.get_mut(&handle).unwrap();
                entry.budgeted = false;
                self.budgeted_bytes -= entry.gpu_memory_size;
                res.budget_changed_to_no = true;
            }
        } else {
            debug_assert!(budgeted);
            self.entries.get_mut(&handle).unwrap().shareable = shareable;
        }

        // refAndMakeResourceMRU
        if self.entries[&handle].in_purgeable_queue {
            self.remove_from_purgeable_queue(handle);
            self.add_to_nonpurgeable_array(handle);
            res.moved_out_of_purgeable = true;
        }

        let (raw_token, wrapped_updates) = self.next_use_token();
        let entry = self.entries.get_mut(&handle).unwrap();
        let assigned_token = Self::assign_use_token_for_size(entry.gpu_memory_size, raw_token);
        entry.last_use_token = assigned_token;
        res.new_use_token = assigned_token;

        (res, wrapped_updates)
    }

    /// Exact port of `ResourceCache::processReturnedResource` state transition.
    pub fn process_returned_resource(
        &mut self,
        handle: usize,
        is_reusable: bool,
        is_purgeable: bool,
        new_gpu_memory_size: usize,
        delete_asap: bool,
        now_ns: u64,
    ) -> (ReturnedResourceResult, Vec<(usize, u32)>) {
        debug_assert!(self.entries.contains_key(&handle));
        let mut res = ReturnedResourceResult {
            is_protected: self.entries[&handle].is_protected,
            ..Default::default()
        };

        if self.entries[&handle].shareable != Shareable::No {
            if is_reusable {
                self.entries.get_mut(&handle).unwrap().shareable = Shareable::No;
                res.shareable_reset_to_no = true;
            }
        } else if is_reusable {
            if !self.entries[&handle].available_for_reuse {
                self.add_to_resource_map(handle);
                res.added_to_map = true;

                let entry = self.entries.get_mut(&handle).unwrap();
                if !entry.budgeted {
                    entry.budgeted = true;
                    self.budgeted_bytes += entry.gpu_memory_size;
                    res.budget_changed_to_yes = true;
                }
            }
        }

        // Update GPU memory size
        let old_size = self.entries[&handle].gpu_memory_size;
        res.old_gpu_memory_size = old_size;
        res.new_gpu_memory_size = new_gpu_memory_size;
        if old_size != new_gpu_memory_size {
            let entry = self.entries.get_mut(&handle).unwrap();
            entry.gpu_memory_size = new_gpu_memory_size;
            if entry.budgeted {
                self.budgeted_bytes -= old_size;
                self.budgeted_bytes += new_gpu_memory_size;
            }
            res.size_changed = true;
        }
        res.budgeted_now = self.entries[&handle].budgeted;

        let (raw_token, wrapped_updates) = self.next_use_token();
        let entry = self.entries.get_mut(&handle).unwrap();
        let assigned_token = Self::assign_use_token_for_size(entry.gpu_memory_size, raw_token);
        entry.last_use_token = assigned_token;
        res.new_use_token = assigned_token;

        if !is_purgeable {
            return (res, wrapped_updates);
        }

        self.remove_from_nonpurgeable_array(handle);

        if delete_asap {
            // Immediate purge (matches ResourceCache::purgeResource with DeleteASAP::kYes)
            self.remove_from_resource_map(handle);
            let removed = self.entries.remove(&handle).unwrap();
            debug_assert!(removed.budgeted);
            self.budgeted_bytes -= removed.gpu_memory_size;
            res.purged_immediately = true;
        } else {
            self.entries.get_mut(&handle).unwrap().last_access_ns = now_ns;
            self.insert_into_purgeable_queue(handle);
            res.moved_to_purgeable = true;
        }

        (res, wrapped_updates)
    }

    /// Exact port of `ResourceCache::purgeResource` for a resource currently in `purgeable_queue`.
    pub fn purge_single_purgeable(&mut self, handle: usize) -> Option<PurgedResourceInfo> {
        let entry = self.entries.get(&handle)?;
        debug_assert!(entry.in_purgeable_queue);
        debug_assert!(entry.budgeted);

        let info = PurgedResourceInfo {
            handle,
            gpu_memory_size: entry.gpu_memory_size,
            is_protected: entry.is_protected,
            was_in_purgeable_queue: true,
            was_unbudgeted: false,
        };

        self.remove_from_resource_map(handle);
        self.remove_from_purgeable_queue(handle);
        self.entries.remove(&handle);
        self.budgeted_bytes -= info.gpu_memory_size;
        Some(info)
    }

    /// Exact port of `ResourceCache::purgeAsNeeded` eviction loop (after proxyCache free).
    pub fn purge_as_needed(&mut self) -> Vec<PurgedResourceInfo> {
        let mut purged = Vec::new();
        while self.overbudget() {
            let Some(top) = self.top_of_purgeable_queue() else {
                break;
            };
            if self.entries[&top].last_use_token == MAX_USE_TOKEN {
                debug_assert_eq!(self.entries[&top].gpu_memory_size, 0);
                break;
            }
            if let Some(info) = self.purge_single_purgeable(top) {
                purged.push(info);
            }
        }
        purged
    }

    /// Sorts the purgeable queue by `last_use_token` ascending (exact match to
    /// `fPurgeableQueue.sort()`) and returns all handles in sorted order so the caller can check
    /// `lastAccessTime` and purge with optional `quitPurgingTime`.
    pub fn sorted_purgeable_handles(&mut self) -> Vec<usize> {
        let entries_ref = &self.entries;
        self.purgeable_queue
            .sort_by_key(|h| entries_ref[h].last_use_token);
        for (i, &h) in self.purgeable_queue.iter().enumerate() {
            self.entries.get_mut(&h).unwrap().array_index = i;
        }
        self.purgeable_queue.clone()
    }

    /// Exact port of `ResourceCache::shutdown()` teardown order:
    /// drains `nonpurgeable_resources` from back, then `purgeable_queue` from top.
    pub fn shutdown(&mut self) -> Vec<PurgedResourceInfo> {
        let mut result = Vec::with_capacity(self.entries.len());

        while let Some(&back) = self.nonpurgeable_resources.last() {
            self.remove_from_nonpurgeable_array(back);
            if self.entries[&back].available_for_reuse {
                self.remove_from_resource_map(back);
            }
            let entry = self.entries.remove(&back).unwrap();
            if entry.budgeted {
                self.budgeted_bytes = self.budgeted_bytes.saturating_sub(entry.gpu_memory_size);
            }
            result.push(PurgedResourceInfo {
                handle: back,
                gpu_memory_size: entry.gpu_memory_size,
                is_protected: entry.is_protected,
                was_in_purgeable_queue: false,
                was_unbudgeted: !entry.budgeted,
            });
        }

        while let Some(top) = self.top_of_purgeable_queue() {
            self.remove_from_purgeable_queue(top);
            if self.entries[&top].available_for_reuse {
                self.remove_from_resource_map(top);
            }
            let entry = self.entries.remove(&top).unwrap();
            if entry.budgeted {
                self.budgeted_bytes = self.budgeted_bytes.saturating_sub(entry.gpu_memory_size);
            }
            result.push(PurgedResourceInfo {
                handle: top,
                gpu_memory_size: entry.gpu_memory_size,
                is_protected: entry.is_protected,
                was_in_purgeable_queue: true,
                was_unbudgeted: !entry.budgeted,
            });
        }

        self.resource_map.clear();
        self.findable_count = 0;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: u32) -> KeyWords {
        KeyWords(vec![id, 1 | (1 << 16), id])
    }

    #[test]
    fn budget_and_lru_eviction() {
        let mut cache = ResourceCacheState::new(10);
        // Insert 10-byte non-shareable resource
        cache.insert_resource(1, key(1), 10, false, true, Shareable::No, 100);
        assert_eq!(cache.counters().resource_count, 1);
        assert_eq!(cache.counters().budgeted_bytes, 10);
        assert_eq!(cache.counters().findable_count, 0);

        // Insert 2-byte resource -> overbudget, but neither is purgeable
        cache.insert_resource(2, key(2), 2, false, true, Shareable::No, 200);
        assert!(cache.overbudget());
        assert!(cache.purge_as_needed().is_empty());

        // Return resource 2 -> becomes purgeable and findable
        let (ret, _) = cache.process_returned_resource(2, true, true, 2, false, 300);
        assert!(ret.added_to_map);
        assert!(ret.moved_to_purgeable);
        assert_eq!(cache.top_of_purgeable_queue(), Some(2));
        assert_eq!(cache.counters().purgeable_bytes, 2);

        // purge_as_needed evicts resource 2 to get back within budget (10 <= 10)
        let purged = cache.purge_as_needed();
        assert_eq!(purged.len(), 1);
        assert_eq!(purged[0].handle, 2);
        assert_eq!(cache.counters().budgeted_bytes, 10);
        assert_eq!(cache.counters().purgeable_bytes, 0);
        assert_eq!(cache.counters().resource_count, 1);
    }

    #[test]
    fn zero_sized_resources_never_purged_for_budget() {
        let mut cache = ResourceCacheState::new(5);
        let (tok0, _) = cache.insert_resource(10, key(10), 0, false, true, Shareable::No, 100);
        assert_eq!(tok0, MAX_USE_TOKEN);
        cache.process_returned_resource(10, true, true, 0, false, 110);

        cache.insert_resource(20, key(20), 6, false, true, Shareable::No, 120);
        assert!(cache.overbudget());
        // Resource 10 is purgeable but zero-sized (MAX_USE_TOKEN), so purge_as_needed stops!
        let purged = cache.purge_as_needed();
        assert!(purged.is_empty());
        assert_eq!(cache.counters().resource_count, 2);
    }

    #[test]
    fn shareable_and_scratch_lookup_and_delete_asap() {
        let mut cache = ResourceCacheState::new(100);
        cache.insert_resource(1, key(7), 8, false, false, Shareable::No, 10);
        assert_eq!(cache.counters().budgeted_bytes, 0);

        // Return unbudgeted non-shareable -> becomes budgeted & findable
        let (ret, _) = cache.process_returned_resource(1, true, true, 8, false, 20);
        assert!(ret.budget_changed_to_yes);
        assert_eq!(cache.counters().budgeted_bytes, 8);

        // Reuse as scratch with unavailable set
        let mut unavail = HashSet::new();
        let (f1, _) = cache.find_and_ref_resource(&key(7), true, Shareable::Scratch, Some(&unavail));
        assert!(f1.found);
        assert_eq!(f1.handle, 1);
        assert!(f1.moved_out_of_purgeable);

        unavail.insert(1);
        let (f2, _) = cache.find_and_ref_resource(&key(7), true, Shareable::Scratch, Some(&unavail));
        assert!(!f2.found);

        // Return with delete_asap=true -> purged immediately
        let (ret2, _) = cache.process_returned_resource(1, true, true, 8, true, 30);
        assert!(ret2.shareable_reset_to_no);
        assert!(ret2.purged_immediately);
        assert_eq!(cache.counters().resource_count, 0);
        assert_eq!(cache.counters().budgeted_bytes, 0);
    }

    #[test]
    fn use_token_wraparound_preserves_lru_order() {
        let mut cache = ResourceCacheState::new(100);
        cache.use_token = MAX_USE_TOKEN - 2;
        cache.insert_resource(1, key(1), 4, false, true, Shareable::No, 10);
        cache.insert_resource(2, key(2), 4, false, true, Shareable::No, 20);
        // Now use_token == MAX_USE_TOKEN. Next insert triggers wraparound!
        let (tok3, updates) = cache.insert_resource(3, key(3), 4, false, true, Shareable::No, 30);
        assert_eq!(updates.len(), 2);
        assert_eq!(tok3, 2);
        assert_eq!(cache.get_entry(1).unwrap().last_use_token, 0);
        assert_eq!(cache.get_entry(2).unwrap().last_use_token, 1);
        assert_eq!(cache.get_entry(3).unwrap().last_use_token, 2);
    }
}
