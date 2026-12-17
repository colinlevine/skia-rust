//! Safe Rust port of `src/core/SkResourceCache.cpp` and
//! `src/core/SkSynchronizedResourceCache.cpp`.
//!
//! Provides:
//! - `ResourceKey`: inline-optimized `u32`-word key matching `SkResourceCache::Key`
//!   layout and wyhash32 hashing.
//! - `ResourceCache`: open-addressing hash index + O(1) doubly-linked LRU
//!   eviction list, byte/count budgeting, duplicate-key reuse/eviction policy,
//!   `sharedID` group purging, and `visit_all` traversal.
//! - `SynchronizedResourceCache`: `Mutex`-synchronized wrapper matching
//!   `SkSynchronizedResourceCache`.

use crate::checksum::hash32_words;
use skia_rs_runtime_sync::shared_state::DEFAULT_RESOURCE_CACHE_TOTAL_BYTE_LIMIT;
use std::sync::Mutex;

/// Default count limit when backed by a discardable memory factory
/// (`SK_DISCARDABLEMEMORY_SCALEDIMAGECACHE_COUNT_LIMIT`).
pub const DEFAULT_DISCARDABLE_COUNT_LIMIT: i32 = 1024;

/// Default byte limit for the global image/resource cache
/// (`SK_DEFAULT_IMAGE_CACHE_LIMIT`).
pub const DEFAULT_IMAGE_CACHE_LIMIT: usize = DEFAULT_RESOURCE_CACHE_TOTAL_BYTE_LIMIT;

/// Inline storage threshold in `u32` words (48 bytes, covering nearly all Skia
/// resource cache keys without heap allocation).
const INLINE_KEY_WORDS: usize = 12;

#[derive(Clone, Debug)]
enum KeyWords {
    Inline([u32; INLINE_KEY_WORDS], usize),
    Heap(Box<[u32]>),
}

impl KeyWords {
    #[inline]
    fn from_slice(words: &[u32]) -> Self {
        if words.len() <= INLINE_KEY_WORDS {
            let mut buf = [0u32; INLINE_KEY_WORDS];
            buf[..words.len()].copy_from_slice(words);
            Self::Inline(buf, words.len())
        } else {
            Self::Heap(words.to_vec().into_boxed_slice())
        }
    }

    #[inline]
    fn as_slice(&self) -> &[u32] {
        match self {
            Self::Inline(buf, len) => &buf[..*len],
            Self::Heap(boxed) => boxed,
        }
    }
}

/// Owned copy of an `SkResourceCache::Key`'s `u32` word representation.
#[derive(Clone, Debug)]
pub struct ResourceKey {
    words: KeyWords,
}

impl ResourceKey {
    /// Creates a `ResourceKey` from raw `u32` words matching `SkResourceCache::Key::as32()`.
    #[inline]
    pub fn from_words(words: &[u32]) -> Self {
        Self {
            words: KeyWords::from_slice(words),
        }
    }

    /// Constructs a properly initialized `ResourceKey` matching `SkResourceCache::Key::init`.
    ///
    /// `namespace_id` is encoded in 64-bit word order (2 `u32` words on 64-bit),
    /// followed by `payload_words`.
    pub fn build(namespace_id: u64, shared_id: u64, payload_words: &[u32]) -> Self {
        let local_32s = 6usize; // count32 + hash + shared_lo + shared_hi + ns_lo + ns_hi
        let count32 = (local_32s + payload_words.len()) as i32;
        let mut words = Vec::with_capacity(local_32s + payload_words.len());
        words.push(count32 as u32);
        words.push(0); // hash placeholder
        words.push((shared_id & 0xFFFF_FFFF) as u32);
        words.push((shared_id >> 32) as u32);
        words.push((namespace_id & 0xFFFF_FFFF) as u32);
        words.push((namespace_id >> 32) as u32);
        words.extend_from_slice(payload_words);
        let hash = hash32_words(&words[2..], 0);
        words[1] = hash;
        Self::from_words(&words)
    }

    /// Returns the raw `u32` word slice.
    #[inline]
    pub fn as_words(&self) -> &[u32] {
        self.words.as_slice()
    }

    /// Returns the precomputed 32-bit hash stored in `words[1]`.
    #[inline]
    pub fn hash_u32(&self) -> u32 {
        self.as_words().get(1).copied().unwrap_or(0)
    }

    /// Returns the 64-bit sharedID stored in `(words[3] << 32) | words[2]`.
    #[inline]
    pub fn shared_id(&self) -> u64 {
        let w = self.as_words();
        if w.len() >= 4 {
            ((w[3] as u64) << 32) | (w[2] as u64)
        } else {
            0
        }
    }

    /// Returns the byte size of this key (`fCount32 << 2`).
    #[inline]
    pub fn byte_size(&self) -> usize {
        self.as_words().len() * 4
    }
}

impl PartialEq for ResourceKey {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_words() == other.as_words()
    }
}

impl Eq for ResourceKey {}

/// Extracts the precomputed `fHash` (`words[1]`) from a raw key word slice.
#[inline]
fn key_slice_hash(words: &[u32]) -> u32 {
    words.get(1).copied().unwrap_or(0)
}

// ============================================================================
// Open-addressing hash table with backward-shift deletion (zero tombstones)
// ============================================================================

const EMPTY_SLOT: usize = usize::MAX;

#[derive(Clone, Copy)]
struct Bucket {
    hash: u32,
    slot: usize,
}

struct KeyIndexTable {
    buckets: Vec<Bucket>,
    len: usize,
}

impl KeyIndexTable {
    fn new() -> Self {
        Self {
            buckets: Vec::new(),
            len: 0,
        }
    }

    #[inline]
    fn len(&self) -> usize {
        self.len
    }

    fn clear(&mut self) {
        for b in &mut self.buckets {
            b.slot = EMPTY_SLOT;
        }
        self.len = 0;
    }

    fn grow(&mut self) {
        let new_cap = if self.buckets.is_empty() {
            8
        } else {
            self.buckets.len() * 2
        };
        let mask = new_cap - 1;
        let mut new_buckets = vec![
            Bucket {
                hash: 0,
                slot: EMPTY_SLOT
            };
            new_cap
        ];
        for &b in &self.buckets {
            if b.slot != EMPTY_SLOT {
                let mut i = (b.hash as usize) & mask;
                while new_buckets[i].slot != EMPTY_SLOT {
                    i = (i + 1) & mask;
                }
                new_buckets[i] = b;
            }
        }
        self.buckets = new_buckets;
    }

    #[inline]
    fn find(&self, hash: u32, eq: impl Fn(usize) -> bool) -> Option<usize> {
        if self.buckets.is_empty() {
            return None;
        }
        let mask = self.buckets.len() - 1;
        let mut i = (hash as usize) & mask;
        loop {
            let b = self.buckets[i];
            if b.slot == EMPTY_SLOT {
                return None;
            }
            if b.hash == hash && eq(b.slot) {
                return Some(b.slot);
            }
            i = (i + 1) & mask;
        }
    }

    fn insert(&mut self, hash: u32, slot: usize) {
        if self.buckets.is_empty() || (self.len + 1) * 4 > self.buckets.len() * 3 {
            self.grow();
        }
        let mask = self.buckets.len() - 1;
        let mut i = (hash as usize) & mask;
        while self.buckets[i].slot != EMPTY_SLOT {
            i = (i + 1) & mask;
        }
        self.buckets[i] = Bucket { hash, slot };
        self.len += 1;
    }

    fn remove(&mut self, hash: u32, eq: impl Fn(usize) -> bool) -> Option<usize> {
        if self.buckets.is_empty() {
            return None;
        }
        let mask = self.buckets.len() - 1;
        let mut hole = (hash as usize) & mask;
        loop {
            let b = self.buckets[hole];
            if b.slot == EMPTY_SLOT {
                return None;
            }
            if b.hash == hash && eq(b.slot) {
                break;
            }
            hole = (hole + 1) & mask;
        }
        let removed_slot = self.buckets[hole].slot;
        self.len -= 1;

        let mut cur = (hole + 1) & mask;
        loop {
            let b = self.buckets[cur];
            if b.slot == EMPTY_SLOT {
                self.buckets[hole].slot = EMPTY_SLOT;
                break;
            }
            let ideal = (b.hash as usize) & mask;
            if (hole.wrapping_sub(ideal) & mask) < (cur.wrapping_sub(ideal) & mask) {
                self.buckets[hole] = b;
                hole = cur;
            }
            cur = (cur + 1) & mask;
        }
        Some(removed_slot)
    }
}

// ============================================================================
// ResourceCache
// ============================================================================

struct RecSlot {
    key: ResourceKey,
    shared_id: u64,
    bytes_used: usize,
    rec: usize,
    active: bool,
    prev: Option<usize>,
    next: Option<usize>,
}

/// Snapshot of `SkResourceCache` budget and usage counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceCacheStats {
    pub total_bytes_used: usize,
    pub total_byte_limit: usize,
    pub single_allocation_byte_limit: usize,
    pub count: i32,
}

/// Hash-indexed LRU resource cache matching `SkResourceCache`.
pub struct ResourceCache {
    slots: Vec<RecSlot>,
    free_list: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
    table: KeyIndexTable,
    has_discardable_factory: bool,
    discardable_count_limit: i32,
    total_bytes_used: usize,
    total_byte_limit: usize,
    single_allocation_byte_limit: usize,
    count: i32,
}

impl ResourceCache {
    /// Creates a cache configured with either a discardable factory mode or a
    /// fixed byte budget, matching both `SkResourceCache` constructors.
    pub fn new(
        has_discardable_factory: bool,
        byte_limit: usize,
        discardable_count_limit: i32,
    ) -> Self {
        Self {
            slots: Vec::new(),
            free_list: Vec::new(),
            head: None,
            tail: None,
            table: KeyIndexTable::new(),
            has_discardable_factory,
            discardable_count_limit: if discardable_count_limit > 0 {
                discardable_count_limit
            } else {
                DEFAULT_DISCARDABLE_COUNT_LIMIT
            },
            total_bytes_used: 0,
            total_byte_limit: if has_discardable_factory {
                0
            } else {
                byte_limit
            },
            single_allocation_byte_limit: 0,
            count: 0,
        }
    }

    /// Convenience constructor for fixed-byte-budget mode.
    pub fn new_byte_limit(byte_limit: usize) -> Self {
        Self::new(false, byte_limit, DEFAULT_DISCARDABLE_COUNT_LIMIT)
    }

    /// Convenience constructor for discardable-factory mode.
    pub fn new_discardable(count_limit: i32) -> Self {
        Self::new(true, 0, count_limit)
    }

    #[inline]
    pub fn stats(&self) -> ResourceCacheStats {
        ResourceCacheStats {
            total_bytes_used: self.total_bytes_used,
            total_byte_limit: self.total_byte_limit,
            single_allocation_byte_limit: self.single_allocation_byte_limit,
            count: self.count,
        }
    }

    #[inline]
    pub fn total_bytes_used(&self) -> usize {
        self.total_bytes_used
    }

    #[inline]
    pub fn total_byte_limit(&self) -> usize {
        self.total_byte_limit
    }

    #[inline]
    pub fn count(&self) -> i32 {
        self.count
    }

    #[inline]
    pub fn has_discardable_factory(&self) -> bool {
        self.has_discardable_factory
    }

    #[inline]
    pub fn set_single_allocation_byte_limit(&mut self, new_limit: usize) -> usize {
        let old = self.single_allocation_byte_limit;
        self.single_allocation_byte_limit = new_limit;
        old
    }

    #[inline]
    pub fn single_allocation_byte_limit(&self) -> usize {
        self.single_allocation_byte_limit
    }

    #[inline]
    pub fn effective_single_allocation_byte_limit(&self) -> usize {
        let mut limit = self.single_allocation_byte_limit;
        if !self.has_discardable_factory {
            if limit == 0 {
                limit = self.total_byte_limit;
            } else {
                limit = limit.min(self.total_byte_limit);
            }
        }
        limit
    }

    fn alloc_slot(
        &mut self,
        key: ResourceKey,
        shared_id: u64,
        bytes_used: usize,
        rec: usize,
    ) -> usize {
        let entry = RecSlot {
            key,
            shared_id,
            bytes_used,
            rec,
            active: true,
            prev: None,
            next: None,
        };
        if let Some(id) = self.free_list.pop() {
            self.slots[id] = entry;
            id
        } else {
            let id = self.slots.len();
            self.slots.push(entry);
            id
        }
    }

    fn release_from_list(&mut self, id: usize) {
        let prev = self.slots[id].prev;
        let next = self.slots[id].next;

        if let Some(p) = prev {
            self.slots[p].next = next;
        } else {
            debug_assert_eq!(self.head, Some(id));
            self.head = next;
        }

        if let Some(n) = next {
            self.slots[n].prev = prev;
        } else {
            debug_assert_eq!(self.tail, Some(id));
            self.tail = prev;
        }

        self.slots[id].prev = None;
        self.slots[id].next = None;
    }

    fn move_to_head(&mut self, id: usize) {
        if self.head == Some(id) {
            return;
        }
        debug_assert!(self.head.is_some());
        debug_assert!(self.tail.is_some());

        self.release_from_list(id);
        let old_head = self.head.expect("non-empty list must have head");
        self.slots[old_head].prev = Some(id);
        self.slots[id].next = Some(old_head);
        self.slots[id].prev = None;
        self.head = Some(id);
    }

    fn add_to_head(&mut self, id: usize) {
        let old_head = self.head;
        self.slots[id].prev = None;
        self.slots[id].next = old_head;
        if let Some(h) = old_head {
            self.slots[h].prev = Some(id);
        }
        self.head = Some(id);
        if self.tail.is_none() {
            self.tail = Some(id);
        }
        self.total_bytes_used += self.slots[id].bytes_used;
        self.count += 1;
    }

    fn remove_slot<D>(&mut self, id: usize, delete_rec: &mut D)
    where
        D: FnMut(usize),
    {
        debug_assert!(self.slots[id].active);
        let used = self.slots[id].bytes_used;
        let rec = self.slots[id].rec;
        let hash = self.slots[id].key.hash_u32();
        debug_assert!(used <= self.total_bytes_used);

        self.release_from_list(id);
        let removed = self.table.remove(hash, |s| s == id);
        debug_assert_eq!(removed, Some(id));

        self.total_bytes_used -= used;
        self.count -= 1;
        self.slots[id].active = false;
        self.slots[id].rec = 0;
        self.slots[id].bytes_used = 0;
        self.free_list.push(id);

        delete_rec(rec);
    }

    /// Searches for `key_words`. If found, invokes `visitor(rec)`:
    /// - `true` => promotes record to MRU head and returns `true`.
    /// - `false` => record is stale; removes & deletes it and returns `false`.
    pub fn find<V, P, D>(
        &mut self,
        key_words: &[u32],
        mut visitor: V,
        mut can_be_purged: P,
        mut delete_rec: D,
    ) -> bool
    where
        V: FnMut(usize) -> bool,
        P: FnMut(usize) -> bool,
        D: FnMut(usize),
    {
        let hash = key_slice_hash(key_words);
        let found = self
            .table
            .find(hash, |slot_id| self.slots[slot_id].key.as_words() == key_words);
        let Some(slot_id) = found else {
            return false;
        };
        let rec = self.slots[slot_id].rec;
        if visitor(rec) {
            self.move_to_head(slot_id);
            true
        } else {
            debug_assert!(can_be_purged(rec));
            let _ = &mut can_be_purged;
            self.remove_slot(slot_id, &mut delete_rec);
            false
        }
    }

    /// Inserts `rec` with `key_words`, handling preexisting duplicate keys
    /// identically to `SkResourceCache::add`, invoking `post_add_install`, and
    /// purging over-budget entries from the LRU tail.
    #[allow(clippy::too_many_arguments)]
    pub fn add<P, I, D>(
        &mut self,
        key_words: &[u32],
        shared_id: u64,
        bytes_used: usize,
        rec: usize,
        mut can_be_purged: P,
        mut post_add_install: I,
        mut delete_rec: D,
    ) where
        P: FnMut(usize) -> bool,
        I: FnMut(usize),
        D: FnMut(usize),
    {
        let hash = key_slice_hash(key_words);
        let preexisting = self
            .table
            .find(hash, |slot_id| self.slots[slot_id].key.as_words() == key_words);
        if let Some(prev_slot) = preexisting {
            let prev_rec = self.slots[prev_slot].rec;
            if can_be_purged(prev_rec) {
                self.remove_slot(prev_slot, &mut delete_rec);
            } else {
                post_add_install(prev_rec);
                delete_rec(rec);
                return;
            }
        }

        let key = ResourceKey::from_words(key_words);
        let slot_id = self.alloc_slot(key, shared_id, bytes_used, rec);
        self.add_to_head(slot_id);
        self.table.insert(hash, slot_id);
        post_add_install(rec);

        self.purge_as_needed(false, can_be_purged, delete_rec);
    }

    /// Purges purgeable entries from the LRU tail until under budget (or all
    /// purgeable entries when `force_purge` is true).
    pub fn purge_as_needed<P, D>(
        &mut self,
        force_purge: bool,
        mut can_be_purged: P,
        mut delete_rec: D,
    ) where
        P: FnMut(usize) -> bool,
        D: FnMut(usize),
    {
        let (byte_limit, count_limit) = if self.has_discardable_factory {
            (u32::MAX as usize, self.discardable_count_limit)
        } else {
            (self.total_byte_limit, i32::MAX)
        };

        let mut cur = self.tail;
        while let Some(id) = cur {
            if !force_purge && self.total_bytes_used < byte_limit && self.count < count_limit {
                break;
            }
            let prev = self.slots[id].prev;
            let rec = self.slots[id].rec;
            if can_be_purged(rec) {
                self.remove_slot(id, &mut delete_rec);
            }
            cur = prev;
        }
    }

    /// Purges all purgeable entries matching a non-zero `shared_id`.
    pub fn purge_shared_id<P, D>(
        &mut self,
        shared_id: u64,
        mut can_be_purged: P,
        mut delete_rec: D,
    ) where
        P: FnMut(usize) -> bool,
        D: FnMut(usize),
    {
        if shared_id == 0 {
            return;
        }
        let mut cur = self.tail;
        while let Some(id) = cur {
            let prev = self.slots[id].prev;
            if self.slots[id].shared_id == shared_id {
                let rec = self.slots[id].rec;
                if can_be_purged(rec) {
                    self.remove_slot(id, &mut delete_rec);
                }
            }
            cur = prev;
        }
    }

    /// Visits every record in the cache from LRU tail to MRU head (matching
    /// `SkResourceCache::visitAll`).
    pub fn visit_all<V>(&self, mut visitor: V)
    where
        V: FnMut(usize),
    {
        let mut cur = self.tail;
        while let Some(id) = cur {
            visitor(self.slots[id].rec);
            cur = self.slots[id].prev;
        }
    }

    /// Updates `total_byte_limit`, triggering `purge_as_needed` if the limit
    /// was lowered, and returns the previous limit.
    pub fn set_total_byte_limit<P, D>(
        &mut self,
        new_limit: usize,
        can_be_purged: P,
        delete_rec: D,
    ) -> usize
    where
        P: FnMut(usize) -> bool,
        D: FnMut(usize),
    {
        let prev = self.total_byte_limit;
        self.total_byte_limit = new_limit;
        if new_limit < prev {
            self.purge_as_needed(false, can_be_purged, delete_rec);
        }
        prev
    }

    /// Removes and deletes every record in head-to-tail order (matching
    /// `~SkResourceCache()`).
    pub fn clear<D>(&mut self, mut delete_rec: D)
    where
        D: FnMut(usize),
    {
        let mut recs = Vec::with_capacity(self.count.max(0) as usize);
        let mut cur = self.head;
        while let Some(id) = cur {
            recs.push(self.slots[id].rec);
            cur = self.slots[id].next;
        }
        self.slots.clear();
        self.free_list.clear();
        self.head = None;
        self.tail = None;
        self.table.clear();
        self.total_bytes_used = 0;
        self.count = 0;
        for rec in recs {
            delete_rec(rec);
        }
    }

    /// Validates internal LRU doubly-linked list and hash table invariants
    /// (matching `SkResourceCache::validate()`).
    pub fn validate(&self) -> bool {
        if self.head.is_none() {
            return self.tail.is_none()
                && self.total_bytes_used == 0
                && self.count == 0
                && self.table.len() == 0;
        }
        let Some(head) = self.head else {
            return false;
        };
        let Some(tail) = self.tail else {
            return false;
        };
        if head == tail {
            return self.slots[head].prev.is_none()
                && self.slots[head].next.is_none()
                && self.slots[head].bytes_used == self.total_bytes_used
                && self.count == 1
                && self.table.len() == 1;
        }
        if self.slots[head].prev.is_some()
            || self.slots[head].next.is_none()
            || self.slots[tail].next.is_some()
            || self.slots[tail].prev.is_none()
        {
            return false;
        }

        let mut used = 0usize;
        let mut count = 0i32;
        let mut cur = Some(head);
        while let Some(id) = cur {
            if !self.slots[id].active {
                return false;
            }
            count += 1;
            used += self.slots[id].bytes_used;
            if used > self.total_bytes_used {
                return false;
            }
            cur = self.slots[id].next;
        }
        if count != self.count || used != self.total_bytes_used {
            return false;
        }
        if self.table.len() != count as usize {
            return false;
        }

        let mut cur = Some(tail);
        while let Some(id) = cur {
            if count <= 0 {
                return false;
            }
            count -= 1;
            if used < self.slots[id].bytes_used {
                return false;
            }
            used -= self.slots[id].bytes_used;
            cur = self.slots[id].prev;
        }
        count == 0 && used == 0
    }
}

/// Thread-safe wrapper around `ResourceCache` matching `SkSynchronizedResourceCache`.
pub struct SynchronizedResourceCache {
    inner: Mutex<ResourceCache>,
}

impl SynchronizedResourceCache {
    pub fn new_byte_limit(byte_limit: usize) -> Self {
        Self {
            inner: Mutex::new(ResourceCache::new_byte_limit(byte_limit)),
        }
    }

    pub fn new_discardable(count_limit: i32) -> Self {
        Self {
            inner: Mutex::new(ResourceCache::new_discardable(count_limit)),
        }
    }

    pub fn with_lock<R>(&self, f: impl FnOnce(&mut ResourceCache) -> R) -> R {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn key_init_and_equality() {
        let k1 = ResourceKey::build(0x1111, 42, &[1, 2, 3]);
        let k2 = ResourceKey::build(0x1111, 42, &[1, 2, 3]);
        let k3 = ResourceKey::build(0x1111, 42, &[1, 2, 4]);
        let k4 = ResourceKey::build(0x2222, 42, &[1, 2, 3]);
        assert_eq!(k1, k2);
        assert_eq!(k1.hash_u32(), k2.hash_u32());
        assert_eq!(k1.shared_id(), 42);
        assert_eq!(k1.byte_size(), 9 * 4);
        assert_ne!(k1, k3);
        assert_ne!(k1, k4);
    }

    #[test]
    fn basic_add_find_lru_and_budget_eviction() {
        // Budget = 300: strict `<` means 300 triggers eviction down to 200 (< 300).
        let mut cache = ResourceCache::new_byte_limit(300);
        let mut deleted = Vec::new();

        let k1 = ResourceKey::build(1, 0, &[1]);
        let k2 = ResourceKey::build(1, 0, &[2]);
        let k3 = ResourceKey::build(1, 0, &[3]);

        cache.add(k1.as_words(), 0, 100, 101, |_| true, |_| {}, |r| deleted.push(r));
        cache.add(k2.as_words(), 0, 100, 102, |_| true, |_| {}, |r| deleted.push(r));
        assert_eq!(cache.total_bytes_used(), 200);
        assert_eq!(cache.count(), 2);
        assert!(cache.validate());

        // Touch k1 -> k1 becomes MRU, k2 becomes LRU.
        let mut seen = 0;
        assert!(cache.find(k1.as_words(), |r| { seen = r; true }, |_| true, |_| {}));
        assert_eq!(seen, 101);
        assert!(cache.validate());

        // Add k3 (100 bytes) -> total 300 >= 300 -> evicts LRU (k2 = 102)!
        cache.add(k3.as_words(), 0, 100, 103, |_| true, |_| {}, |r| deleted.push(r));
        assert_eq!(deleted, vec![102]);
        assert_eq!(cache.total_bytes_used(), 200);
        assert_eq!(cache.count(), 2);
        assert!(cache.validate());

        // k2 is gone, k1 and k3 remain.
        assert!(!cache.find(k2.as_words(), |_| true, |_| true, |_| {}));
        assert!(cache.find(k1.as_words(), |_| true, |_| true, |_| {}));
        assert!(cache.find(k3.as_words(), |_| true, |_| true, |_| {}));
    }

    #[test]
    fn stale_find_removes_and_deletes_record() {
        let mut cache = ResourceCache::new_byte_limit(1024);
        let k = ResourceKey::build(1, 0, &[7]);
        let mut deleted = Vec::new();
        cache.add(k.as_words(), 0, 64, 777, |_| true, |_| {}, |r| deleted.push(r));

        let found = cache.find(k.as_words(), |_| false, |_| true, |r| deleted.push(r));
        assert!(!found);
        assert_eq!(deleted, vec![777]);
        assert_eq!(cache.count(), 0);
        assert_eq!(cache.total_bytes_used(), 0);
        assert!(cache.validate());
    }

    #[test]
    fn duplicate_add_purgeable_vs_pinned() {
        // Mirrors Skia's DEF_TEST(ResourceCache_purge).
        for purgeable in [false, true] {
            let mut cache = ResourceCache::new_byte_limit(1024 * 1024);
            let k = ResourceKey::build(1, 1, &[0]);
            let mut installed = Vec::new();
            let mut deleted = Vec::new();

            cache.add(
                k.as_words(),
                1,
                1024,
                10,
                |_| purgeable,
                |r| installed.push(r),
                |r| deleted.push(r),
            );
            assert_eq!(installed, vec![10]);
            assert!(deleted.is_empty());

            cache.add(
                k.as_words(),
                1,
                1024,
                20,
                |_| purgeable,
                |r| installed.push(r),
                |r| deleted.push(r),
            );
            if purgeable {
                // Purged 10 and installed 20.
                assert_eq!(deleted, vec![10]);
                assert_eq!(installed, vec![10, 20]);
            } else {
                // Reused 10 and deleted 20.
                assert_eq!(deleted, vec![20]);
                assert_eq!(installed, vec![10, 10]);
            }
            assert_eq!(cache.count(), 1);
            assert!(cache.validate());
        }
    }

    #[test]
    fn purge_shared_id_and_zero_shared_id_noop() {
        // Mirrors Skia's test_cache_purge_shared_id.
        let mut cache = ResourceCache::new_byte_limit(1024 * 1024);
        let mut deleted = Vec::new();
        for i in 0..10u32 {
            let sid = (i & 1) as u64;
            let k = ResourceKey::build(9, sid, &[i]);
            cache.add(
                k.as_words(),
                sid,
                32,
                (i + 1) as usize,
                |_| true,
                |_| {},
                |r| deleted.push(r),
            );
        }
        assert_eq!(cache.count(), 10);

        // shared_id == 0 must be a no-op!
        cache.purge_shared_id(0, |_| true, |r| deleted.push(r));
        assert_eq!(cache.count(), 10);

        // Purge shared_id == 1 -> removes all odd entries.
        cache.purge_shared_id(1, |_| true, |r| deleted.push(r));
        assert_eq!(cache.count(), 5);
        assert!(cache.validate());

        for i in 0..10u32 {
            let sid = (i & 1) as u64;
            let k = ResourceKey::build(9, sid, &[i]);
            let found = cache.find(k.as_words(), |_| true, |_| true, |_| {});
            assert_eq!(found, (i & 1) == 0);
        }
    }

    #[test]
    fn discardable_mode_uses_count_limit_and_effective_single_alloc_limit() {
        let mut cache = ResourceCache::new_discardable(4);
        assert_eq!(cache.effective_single_allocation_byte_limit(), 0);
        assert_eq!(cache.set_single_allocation_byte_limit(500), 0);
        assert_eq!(cache.effective_single_allocation_byte_limit(), 500);

        let mut deleted = Vec::new();
        for i in 0..10u32 {
            let k = ResourceKey::build(3, 0, &[i]);
            cache.add(
                k.as_words(),
                0,
                100_000,
                (i + 1) as usize,
                |_| true,
                |_| {},
                |r| deleted.push(r),
            );
        }
        // Strict `< countLimit (4)` -> at most 3 items remain!
        assert_eq!(cache.count(), 3);
        assert_eq!(deleted.len(), 7);
        assert!(cache.validate());

        // Byte-limit cache caps single allocation limit against total_byte_limit.
        let mut fixed = ResourceCache::new_byte_limit(1000);
        assert_eq!(fixed.effective_single_allocation_byte_limit(), 1000);
        fixed.set_single_allocation_byte_limit(2000);
        assert_eq!(fixed.effective_single_allocation_byte_limit(), 1000);
        fixed.set_single_allocation_byte_limit(400);
        assert_eq!(fixed.effective_single_allocation_byte_limit(), 400);
    }

    #[test]
    fn hash_table_collision_and_backward_shift_stress() {
        // Force identical hash values to stress linear probing and backward-shift removal.
        let mut cache = ResourceCache::new_byte_limit(1024 * 1024);
        let mut live = HashSet::new();
        for i in 0..200u32 {
            // Craft raw keys with identical hash (0xDEAD_BEEF) to force collisions!
            let words = [7u32, 0xDEAD_BEEF, 0, 0, 1, 0, i];
            cache.add(&words, 0, 16, (i + 1) as usize, |_| true, |_| {}, |_| {});
            live.insert(i);
        }
        assert_eq!(cache.count(), 200);
        assert!(cache.validate());

        // Remove every 3rd key via stale find, verify all remaining keys are still found.
        for i in (0..200u32).step_by(3) {
            let words = [7u32, 0xDEAD_BEEF, 0, 0, 1, 0, i];
            assert!(!cache.find(&words, |_| false, |_| true, |_| {}));
            live.remove(&i);
        }
        assert!(cache.validate());
        for i in 0..200u32 {
            let words = [7u32, 0xDEAD_BEEF, 0, 0, 1, 0, i];
            let found = cache.find(&words, |r| r == (i + 1) as usize, |_| true, |_| {});
            assert_eq!(found, live.contains(&i));
        }

        let mut visited = Vec::new();
        cache.visit_all(|r| visited.push(r));
        assert_eq!(visited.len(), live.len());

        let mut cleared = Vec::new();
        cache.clear(|r| cleared.push(r));
        assert_eq!(cleared.len(), live.len());
        assert_eq!(cache.count(), 0);
        assert!(cache.validate());
    }

    #[test]
    fn synchronized_resource_cache_multithreaded() {
        let cache = Arc::new(SynchronizedResourceCache::new_byte_limit(4096));
        let mut threads = Vec::new();
        for tid in 0..4u32 {
            let c = Arc::clone(&cache);
            threads.push(thread::spawn(move || {
                for i in 0..100u32 {
                    let k = ResourceKey::build(tid as u64 + 1, 0, &[i]);
                    c.with_lock(|rc| {
                        rc.add(k.as_words(), 0, 64, (i + 1) as usize, |_| true, |_| {}, |_| {});
                        let _ = rc.find(k.as_words(), |_| true, |_| true, |_| {});
                    });
                }
            }));
        }
        for t in threads {
            t.join().unwrap();
        }
        cache.with_lock(|rc| {
            assert!(rc.validate());
            rc.purge_as_needed(true, |_| true, |_| {});
            assert_eq!(rc.count(), 0);
        });
    }

    #[test]
    fn pinned_entries_survive_budget_lowering_and_large_heap_keys_work() {
        let mut cache = ResourceCache::new_byte_limit(1000);
        let mut deleted = Vec::new();
        // Large key (> 12 words) exercises KeyWords::Heap path.
        let large_payload = [1u32, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let k_pinned = ResourceKey::build(55, 7, &large_payload);
        let k_purgeable = ResourceKey::build(55, 7, &[99u32; 16]);
        assert!(k_pinned.as_words().len() > INLINE_KEY_WORDS);

        cache.add(
            k_pinned.as_words(),
            7,
            400,
            1,
            |r| r != 1,
            |_| {},
            |r| deleted.push(r),
        );
        cache.add(
            k_purgeable.as_words(),
            7,
            400,
            2,
            |r| r != 1,
            |_| {},
            |r| deleted.push(r),
        );
        assert_eq!(cache.total_bytes_used(), 800);

        // Lower budget to 100: rec 2 (purgeable) is evicted, rec 1 (pinned) stays!
        let prev = cache.set_total_byte_limit(100, |r| r != 1, |r| deleted.push(r));
        assert_eq!(prev, 1000);
        assert_eq!(deleted, vec![2]);
        assert_eq!(cache.count(), 1);
        assert_eq!(cache.total_bytes_used(), 400);
        assert!(cache.find(k_pinned.as_words(), |r| r == 1, |_| false, |_| {}));

        // purge_shared_id also skips pinned entry.
        cache.purge_shared_id(7, |r| r != 1, |r| deleted.push(r));
        assert_eq!(cache.count(), 1);

        // Raising budget does not purge.
        assert_eq!(cache.set_total_byte_limit(500, |_| true, |_| {}), 100);
        assert_eq!(cache.count(), 1);
        assert!(cache.validate());
    }

    #[test]
    fn visit_all_iterates_tail_to_head() {
        let mut cache = ResourceCache::new_byte_limit(10_000);
        for i in 1..=4u32 {
            let k = ResourceKey::build(1, 0, &[i]);
            cache.add(k.as_words(), 0, 10, i as usize, |_| true, |_| {}, |_| {});
        }
        // Order head->tail is [4, 3, 2, 1], so visit_all (tail->head) sees [1, 2, 3, 4].
        let mut order = Vec::new();
        cache.visit_all(|r| order.push(r));
        assert_eq!(order, vec![1, 2, 3, 4]);
    }
}
