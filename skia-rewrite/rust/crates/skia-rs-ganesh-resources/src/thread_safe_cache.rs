//! Safe Rust port of `src/gpu/ganesh/GrThreadSafeCache.cpp` and
//! `src/gpu/ganesh/GrThreadSafePipelineBuilder.cpp`.
//!
//! Implements:
//! - Index-based LRU doubly-linked list + unique-key lookup map + free-slot recycler
//!   (`ThreadSafeCacheState`)
//! - Atomic pipeline compilation statistics and exact `dump()` / `dumpKeyValuePairs()` formatting
//!   (`PipelineBuilderStats`).

use crate::resource_allocator::{FxHashMap, KeyWords};
use std::borrow::Borrow;
use std::sync::atomic::{AtomicI32, Ordering};

/// Entry kind stored in `GrThreadSafeCache`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ThreadSafeEntryKind {
    Empty = 0,
    View = 1,
    VertexData = 2,
}

#[derive(Clone, Debug)]
struct LruNode {
    key: KeyWords,
    entry_handle: usize,
    kind: ThreadSafeEntryKind,
    last_access_ns: i64,
    prev: Option<usize>,
    next: Option<usize>,
    in_list: bool,
}

/// Safe Rust LRU index & eviction state machine for `GrThreadSafeCache`.
///
/// The head of the doubly-linked list is MRU and the tail is LRU, matching
/// `GrThreadSafeCache::fUniquelyKeyedEntryList`.
#[derive(Clone, Debug, Default)]
pub struct ThreadSafeCacheState {
    nodes: Vec<LruNode>,
    free_slots: Vec<usize>,
    map: FxHashMap<KeyWords, usize>,
    head: Option<usize>, // MRU
    tail: Option<usize>, // LRU
}

impl ThreadSafeCacheState {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn num_entries(&self) -> usize {
        self.map.len()
    }

    /// Approximates memory used by the hash map (matching `SkTDynamicHash::approxBytesUsed`).
    #[inline]
    pub fn approx_bytes_used_for_hash(&self) -> usize {
        self.map.capacity() * std::mem::size_of::<(KeyWords, usize)>()
    }

    #[inline]
    pub fn has<K: Borrow<[u32]> + ?Sized>(&self, key: &K) -> bool {
        self.map.contains_key(key.borrow())
    }

    fn unlink(&mut self, idx: usize) {
        if !self.nodes[idx].in_list {
            return;
        }
        let prev = self.nodes[idx].prev;
        let next = self.nodes[idx].next;
        match prev {
            Some(p) => self.nodes[p].next = next,
            None => self.head = next,
        }
        match next {
            Some(n) => self.nodes[n].prev = prev,
            None => self.tail = prev,
        }
        self.nodes[idx].prev = None;
        self.nodes[idx].next = None;
        self.nodes[idx].in_list = false;
    }

    fn push_head(&mut self, idx: usize) {
        debug_assert!(!self.nodes[idx].in_list);
        self.nodes[idx].prev = None;
        self.nodes[idx].next = self.head;
        match self.head {
            Some(old_head) => self.nodes[old_head].prev = Some(idx),
            None => self.tail = Some(idx),
        }
        self.head = Some(idx);
        self.nodes[idx].in_list = true;
    }

    /// Finds `key` and, if present, moves it to MRU with `now_ns` and returns `(entry_handle, kind)`.
    pub fn find_and_touch<K: Borrow<[u32]> + ?Sized>(
        &mut self,
        key: &K,
        now_ns: i64,
    ) -> Option<(usize, ThreadSafeEntryKind)> {
        let &idx = self.map.get(key.borrow())?;
        self.unlink(idx);
        self.nodes[idx].last_access_ns = now_ns;
        self.push_head(idx);
        Some((self.nodes[idx].entry_handle, self.nodes[idx].kind))
    }

    /// Looks up `key` without modifying LRU order (used by `internalAdd` when key already exists).
    pub fn peek<K: Borrow<[u32]> + ?Sized>(&self, key: &K) -> Option<(usize, ThreadSafeEntryKind)> {
        let &idx = self.map.get(key.borrow())?;
        Some((self.nodes[idx].entry_handle, self.nodes[idx].kind))
    }

    /// Inserts a new entry at MRU head. Returns `false` if `key` already existed.
    pub fn insert_mru(
        &mut self,
        key: KeyWords,
        entry_handle: usize,
        kind: ThreadSafeEntryKind,
        now_ns: i64,
    ) -> bool {
        if self.map.contains_key(&key) {
            return false;
        }
        let idx = if let Some(slot) = self.free_slots.pop() {
            self.nodes[slot] = LruNode {
                key: key.clone(),
                entry_handle,
                kind,
                last_access_ns: now_ns,
                prev: None,
                next: None,
                in_list: false,
            };
            slot
        } else {
            let slot = self.nodes.len();
            self.nodes.push(LruNode {
                key: key.clone(),
                entry_handle,
                kind,
                last_access_ns: now_ns,
                prev: None,
                next: None,
                in_list: false,
            });
            slot
        };
        self.push_head(idx);
        self.map.insert(key, idx);
        true
    }

    /// Removes `key` and returns its `entry_handle` if present.
    pub fn remove<K: Borrow<[u32]> + ?Sized>(&mut self, key: &K) -> Option<usize> {
        let idx = self.map.remove(key.borrow())?;
        self.unlink(idx);
        let handle = self.nodes[idx].entry_handle;
        self.nodes[idx].kind = ThreadSafeEntryKind::Empty;
        self.nodes[idx].entry_handle = 0;
        self.nodes[idx].key = KeyWords::default();
        self.free_slots.push(idx);
        Some(handle)
    }

    /// Drops all entries and returns all removed `entry_handle`s in MRU-to-LRU order.
    pub fn drop_all(&mut self) -> Vec<usize> {
        let mut handles = Vec::with_capacity(self.map.len());
        self.map.clear();
        while let Some(idx) = self.head {
            self.unlink(idx);
            let h = self.nodes[idx].entry_handle;
            self.nodes[idx].kind = ThreadSafeEntryKind::Empty;
            self.nodes[idx].entry_handle = 0;
            self.nodes[idx].key = KeyWords::default();
            self.free_slots.push(idx);
            handles.push(h);
        }
        handles
    }

    /// Iterates from LRU (tail) to MRU (head) dropping entries where `is_uniquely_held(handle)` is
    /// true, stopping early if `should_continue()` returns false (for `dropUniqueRefs`).
    pub fn drop_unique_refs_lru<C, U>(&mut self, mut should_continue: C, mut is_uniquely_held: U) -> Vec<usize>
    where
        C: FnMut() -> bool,
        U: FnMut(usize) -> bool,
    {
        let mut dropped = Vec::new();
        let mut cur = self.tail;
        while let Some(idx) = cur {
            let prev = self.nodes[idx].prev;
            if !should_continue() {
                break;
            }
            let handle = self.nodes[idx].entry_handle;
            if is_uniquely_held(handle) {
                let key = std::mem::take(&mut self.nodes[idx].key);
                self.map.remove(&key);
                self.unlink(idx);
                self.nodes[idx].kind = ThreadSafeEntryKind::Empty;
                self.nodes[idx].entry_handle = 0;
                self.free_slots.push(idx);
                dropped.push(handle);
            }
            cur = prev;
        }
        dropped
    }

    /// Iterates from LRU (tail) to MRU (head) dropping uniquely held entries with
    /// `last_access_ns < purge_time_ns`, stopping as soon as an entry has
    /// `last_access_ns >= purge_time_ns`.
    pub fn drop_unique_refs_older_than<U>(
        &mut self,
        purge_time_ns: i64,
        mut is_uniquely_held: U,
    ) -> Vec<usize>
    where
        U: FnMut(usize) -> bool,
    {
        let mut dropped = Vec::new();
        let mut cur = self.tail;
        while let Some(idx) = cur {
            let prev = self.nodes[idx].prev;
            if self.nodes[idx].last_access_ns >= purge_time_ns {
                break;
            }
            let handle = self.nodes[idx].entry_handle;
            if is_uniquely_held(handle) {
                let key = std::mem::take(&mut self.nodes[idx].key);
                self.map.remove(&key);
                self.unlink(idx);
                self.nodes[idx].kind = ThreadSafeEntryKind::Empty;
                self.nodes[idx].entry_handle = 0;
                self.free_slots.push(idx);
                dropped.push(handle);
            }
            cur = prev;
        }
        dropped
    }
}

// ============================================================================
// GrThreadSafePipelineBuilder::Stats (`src/gpu/ganesh/GrThreadSafePipelineBuilder.cpp`)
// ============================================================================

/// Mirror of `GrThreadSafePipelineBuilder::Stats::ProgramCacheResult`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProgramCacheResult {
    Hit = 0,
    Miss = 1,
    Partial = 2,
}

pub const NUM_PROGRAM_CACHE_RESULTS: usize = 3;

#[inline]
pub const fn cache_result_to_str(idx: usize) -> &'static str {
    match idx {
        0 => "hits",
        1 => "misses",
        2 => "partials",
        _ => "",
    }
}

/// Snapshot of `GrThreadSafePipelineBuilder::Stats`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PipelineBuilderStatsSnapshot {
    pub shader_compilations: i32,
    pub num_inline_compilation_failures: i32,
    pub inline_program_cache_stats: [i32; NUM_PROGRAM_CACHE_RESULTS],
    pub num_pre_compilation_failures: i32,
    pub pre_program_cache_stats: [i32; NUM_PROGRAM_CACHE_RESULTS],
    pub num_compilation_failures: i32,
    pub num_partial_compilation_successes: i32,
    pub num_compilation_successes: i32,
}

/// Exact port of `GrThreadSafePipelineBuilder::Stats::dump(SkString*)`.
/// Note: Matches Skia's exact loop bound `for (int i = 0; i < kNumProgramCacheResults - 1; ++i)`!
pub fn format_pipeline_builder_stats(s: &PipelineBuilderStatsSnapshot) -> String {
    let mut out = String::new();
    out.push_str(&format!("Shader Compilations: {}\n", s.shader_compilations));
    out.push_str(&format!(
        "Number of Inline compile failures {}\n",
        s.num_inline_compilation_failures
    ));
    for i in 0..(NUM_PROGRAM_CACHE_RESULTS - 1) {
        out.push_str(&format!(
            "Inline Program Cache {} {}\n",
            cache_result_to_str(i),
            s.inline_program_cache_stats[i]
        ));
    }
    out.push_str(&format!(
        "Number of precompile failures {}\n",
        s.num_pre_compilation_failures
    ));
    for i in 0..(NUM_PROGRAM_CACHE_RESULTS - 1) {
        out.push_str(&format!(
            "Precompile Program Cache {} {}\n",
            cache_result_to_str(i),
            s.pre_program_cache_stats[i]
        ));
    }
    out.push_str(&format!(
        "Total number of compilation failures {}\n",
        s.num_compilation_failures
    ));
    out.push_str(&format!(
        "Total number of partial compilation successes {}\n",
        s.num_partial_compilation_successes
    ));
    out.push_str(&format!(
        "Total number of compilation successes {}\n",
        s.num_compilation_successes
    ));
    out
}

/// Thread-safe atomic counters mirroring `GrThreadSafePipelineBuilder::Stats`.
#[derive(Debug, Default)]
pub struct PipelineBuilderStats {
    shader_compilations: AtomicI32,
    num_inline_compilation_failures: AtomicI32,
    inline_program_cache_stats: [AtomicI32; NUM_PROGRAM_CACHE_RESULTS],
    num_pre_compilation_failures: AtomicI32,
    pre_program_cache_stats: [AtomicI32; NUM_PROGRAM_CACHE_RESULTS],
    num_compilation_failures: AtomicI32,
    num_partial_compilation_successes: AtomicI32,
    num_compilation_successes: AtomicI32,
}

impl PipelineBuilderStats {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inc_shader_compilations(&self) {
        self.shader_compilations.fetch_add(1, Ordering::SeqCst);
    }

    pub fn inc_inline_cache_result(&self, r: ProgramCacheResult) {
        self.inline_program_cache_stats[r as usize].fetch_add(1, Ordering::SeqCst);
    }

    pub fn inc_pre_cache_result(&self, r: ProgramCacheResult) {
        self.pre_program_cache_stats[r as usize].fetch_add(1, Ordering::SeqCst);
    }

    pub fn snapshot(&self) -> PipelineBuilderStatsSnapshot {
        PipelineBuilderStatsSnapshot {
            shader_compilations: self.shader_compilations.load(Ordering::SeqCst),
            num_inline_compilation_failures: self
                .num_inline_compilation_failures
                .load(Ordering::SeqCst),
            inline_program_cache_stats: [
                self.inline_program_cache_stats[0].load(Ordering::SeqCst),
                self.inline_program_cache_stats[1].load(Ordering::SeqCst),
                self.inline_program_cache_stats[2].load(Ordering::SeqCst),
            ],
            num_pre_compilation_failures: self
                .num_pre_compilation_failures
                .load(Ordering::SeqCst),
            pre_program_cache_stats: [
                self.pre_program_cache_stats[0].load(Ordering::SeqCst),
                self.pre_program_cache_stats[1].load(Ordering::SeqCst),
                self.pre_program_cache_stats[2].load(Ordering::SeqCst),
            ],
            num_compilation_failures: self.num_compilation_failures.load(Ordering::SeqCst),
            num_partial_compilation_successes: self
                .num_partial_compilation_successes
                .load(Ordering::SeqCst),
            num_compilation_successes: self.num_compilation_successes.load(Ordering::SeqCst),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uk(id: u32) -> KeyWords {
        KeyWords::from_raw(&[id, 1 | (1 << 16), id])
    }

    #[test]
    fn thread_safe_cache_lru_eviction_and_recycling() {
        let mut cache = ThreadSafeCacheState::new();
        assert!(cache.insert_mru(uk(1), 101, ThreadSafeEntryKind::View, 10));
        assert!(cache.insert_mru(uk(2), 102, ThreadSafeEntryKind::View, 20));
        assert!(cache.insert_mru(uk(3), 103, ThreadSafeEntryKind::VertexData, 30));
        assert_eq!(cache.num_entries(), 3);

        // Touch key 1 -> now LRU order (tail to head) is 2, 3, 1
        assert_eq!(
            cache.find_and_touch(&uk(1), 40),
            Some((101, ThreadSafeEntryKind::View))
        );

        // Drop entries older than 35 -> 2 (t=20) and 3 (t=30) dropped, 1 (t=40) stays!
        let dropped = cache.drop_unique_refs_older_than(35, |_| true);
        assert_eq!(dropped, vec![102, 103]);
        assert_eq!(cache.num_entries(), 1);
        assert!(cache.has(&uk(1)));
        assert!(!cache.has(&uk(2)));

        // Re-insert reuses recycled slots
        assert!(cache.insert_mru(uk(4), 104, ThreadSafeEntryKind::View, 50));
        assert_eq!(cache.num_entries(), 2);

        // Drop uniquely held until condition stops after 1 eviction
        let remaining = std::cell::Cell::new(1usize);
        let dropped2 = cache.drop_unique_refs_lru(
            || remaining.get() > 0,
            |_h| {
                remaining.set(remaining.get() - 1);
                true
            },
        );
        assert_eq!(dropped2, vec![101]);
        assert_eq!(cache.num_entries(), 1);
    }

    #[test]
    fn pipeline_stats_dump_exact() {
        let snap = PipelineBuilderStatsSnapshot {
            shader_compilations: 12,
            num_inline_compilation_failures: 0,
            inline_program_cache_stats: [5, 7, 1],
            num_pre_compilation_failures: 0,
            pre_program_cache_stats: [2, 3, 0],
            num_compilation_failures: 0,
            num_partial_compilation_successes: 1,
            num_compilation_successes: 11,
        };
        let dumped = format_pipeline_builder_stats(&snap);
        let expected = "\
Shader Compilations: 12\n\
Number of Inline compile failures 0\n\
Inline Program Cache hits 5\n\
Inline Program Cache misses 7\n\
Number of precompile failures 0\n\
Precompile Program Cache hits 2\n\
Precompile Program Cache misses 3\n\
Total number of compilation failures 0\n\
Total number of partial compilation successes 1\n\
Total number of compilation successes 11\n";
        assert_eq!(dumped, expected);
    }
}
