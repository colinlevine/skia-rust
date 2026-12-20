#![forbid(unsafe_code)]

//! Safe Rust LRU cache index and key hashing for `SkImageFilterCache`
//! (ported from `src/core/SkImageFilterCache.cpp`).

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use skia_rs_geometry::{IRect, Matrix};
use skia_rs_math::checksum::hash32;

/// Fast non-cryptographic FxHasher (zero external deps, `#![forbid(unsafe_code)]`).
#[derive(Default)]
struct FxHasher(u64);

impl FxHasher {
    const K: u64 = 0x517cc1b727220a95;

    #[inline]
    fn add_word(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(Self::K);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rem) = bytes.as_chunks::<8>();
        for c in chunks {
            self.add_word(u64::from_ne_bytes(*c));
        }
        let mut tail = 0u64;
        for (i, &b) in rem.iter().enumerate() {
            tail |= (b as u64) << (i * 8);
        }
        if !rem.is_empty() {
            self.add_word(tail);
        }
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add_word(i as u64);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add_word(i);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

type FxHashMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

/// Default cache budget on non-iOS platforms (128 MiB).
pub const K_DEFAULT_CACHE_SIZE: usize = 128 * 1024 * 1024;

/// Size in bytes of `SkImageFilterCacheKey`:
/// `u64 (8) + SkMatrix (40) + SkIRect (16) + u32 (4) + SkIRect (16) + u32 (4) = 88`.
pub const CACHE_KEY_BYTES_LEN: usize = 88;

/// Exact `#[repr(C)]` match for `SkImageFilterCacheKey`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct CacheKey {
    pub unique_id: u64,
    pub matrix: Matrix,
    pub clip_bounds: IRect,
    pub src_gen_id: u32,
    pub src_subset: IRect,
    pub pad: u32,
}

impl CacheKey {
    /// Serializes to the exact packed 88-byte memory image of `SkImageFilterCacheKey`.
    pub fn to_bytes(&self) -> [u8; CACHE_KEY_BYTES_LEN] {
        let mut out = [0u8; CACHE_KEY_BYTES_LEN];
        out[0..8].copy_from_slice(&self.unique_id.to_ne_bytes());
        for i in 0..9 {
            let off = 8 + i * 4;
            out[off..off + 4].copy_from_slice(&self.matrix.mat[i].to_ne_bytes());
        }
        out[44..48].copy_from_slice(&self.matrix.type_mask.to_ne_bytes());
        out[48..52].copy_from_slice(&self.clip_bounds.left.to_ne_bytes());
        out[52..56].copy_from_slice(&self.clip_bounds.top.to_ne_bytes());
        out[56..60].copy_from_slice(&self.clip_bounds.right.to_ne_bytes());
        out[60..64].copy_from_slice(&self.clip_bounds.bottom.to_ne_bytes());
        out[64..68].copy_from_slice(&self.src_gen_id.to_ne_bytes());
        out[68..72].copy_from_slice(&self.src_subset.left.to_ne_bytes());
        out[72..76].copy_from_slice(&self.src_subset.top.to_ne_bytes());
        out[76..80].copy_from_slice(&self.src_subset.right.to_ne_bytes());
        out[80..84].copy_from_slice(&self.src_subset.bottom.to_ne_bytes());
        out[84..88].copy_from_slice(&self.pad.to_ne_bytes());
        out
    }

    /// Exact match for `SkChecksum::Hash32(&key, sizeof(Key))`.
    pub fn hash32(&self) -> u32 {
        let bytes = self.to_bytes();
        hash32(&bytes, 0)
    }
}

/// Raw byte-exact key matching `memcmp(this, &other, sizeof(*this)) == 0`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CacheKeyBytes(pub [u8; CACHE_KEY_BYTES_LEN]);

impl CacheKeyBytes {
    #[inline]
    pub fn from_key(key: &CacheKey) -> Self {
        Self(key.to_bytes())
    }

    #[inline]
    pub fn hash32(&self) -> u32 {
        hash32(&self.0, 0)
    }
}

const NONE_SLOT: u32 = u32::MAX;

struct LruNode {
    key: CacheKeyBytes,
    filter_tag: usize,
    entry_handle: u64,
    bytes: usize,
    prev: u32,
    next: u32,
    filter_prev: u32,
    filter_next: u32,
}

/// Safe Rust O(1) LRU cache index matching `CacheImpl` in `SkImageFilterCache.cpp`.
///
/// Manages key lookup, LRU doubly-linked list ordering, byte-budget eviction,
/// and per-`SkImageFilter*` intrusive O(1) reverse index (`purgeByImageFilter`).
/// The C++ bridge stores the actual `skif::FilterResult` objects indexed by `entry_handle`.
pub struct LruCacheIndex {
    slots: Vec<Option<LruNode>>,
    free_slots: Vec<u32>,
    lookup: FxHashMap<CacheKeyBytes, u32>,
    filter_heads: FxHashMap<usize, u32>,
    head: u32,
    tail: u32,
    max_bytes: usize,
    current_bytes: usize,
    next_handle: u64,
}

impl LruCacheIndex {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            slots: Vec::new(),
            free_slots: Vec::new(),
            lookup: FxHashMap::default(),
            filter_heads: FxHashMap::default(),
            head: NONE_SLOT,
            tail: NONE_SLOT,
            max_bytes,
            current_bytes: 0,
            next_handle: 1,
        }
    }

    #[inline]
    pub fn count(&self) -> usize {
        self.lookup.len()
    }

    #[inline]
    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    #[inline]
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Look up `key`; on hit, move to LRU head and return its `entry_handle`.
    pub fn get(&mut self, key: &CacheKeyBytes) -> Option<u64> {
        let slot = *self.lookup.get(key)?;
        if self.head != slot {
            self.lru_remove(slot);
            self.lru_add_to_head(slot);
        }
        Some(self.slots[slot as usize].as_ref()?.entry_handle)
    }

    /// Zero-allocation insert invoking `on_evict` for each evicted handle.
    pub fn set_with_evict(
        &mut self,
        key: CacheKeyBytes,
        filter_tag: usize,
        bytes: usize,
        mut on_evict: impl FnMut(u64),
    ) -> u64 {
        if let Some(&existing_slot) = self.lookup.get(&key) {
            if let Some(h) = self.remove_internal(existing_slot) {
                on_evict(h);
            }
        }

        let handle = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1);
        if self.next_handle == 0 {
            self.next_handle = 1;
        }

        let node = LruNode {
            key,
            filter_tag,
            entry_handle: handle,
            bytes,
            prev: NONE_SLOT,
            next: NONE_SLOT,
            filter_prev: NONE_SLOT,
            filter_next: NONE_SLOT,
        };
        let slot = if let Some(s) = self.free_slots.pop() {
            self.slots[s as usize] = Some(node);
            s
        } else {
            let s = self.slots.len() as u32;
            self.slots.push(Some(node));
            s
        };

        self.lookup.insert(key, slot);
        self.lru_add_to_head(slot);
        self.current_bytes = self.current_bytes.saturating_add(bytes);
        if filter_tag != 0 {
            self.filter_list_add(filter_tag, slot);
        }

        while self.current_bytes > self.max_bytes {
            let tail_slot = self.tail;
            if tail_slot == NONE_SLOT || tail_slot == slot {
                break;
            }
            if let Some(h) = self.remove_internal(tail_slot) {
                on_evict(h);
            }
        }

        handle
    }

    /// Insert a new entry for `(key, filter_tag)` with size `bytes`.
    /// Returns `(new_entry_handle, evicted_handles)`.
    pub fn set(
        &mut self,
        key: CacheKeyBytes,
        filter_tag: usize,
        bytes: usize,
    ) -> (u64, Vec<u64>) {
        let mut evicted = Vec::new();
        let handle = self.set_with_evict(key, filter_tag, bytes, |h| evicted.push(h));
        (handle, evicted)
    }

    /// Zero-allocation purge invoking `on_evict` for each evicted handle.
    pub fn purge_with_evict(&mut self, mut on_evict: impl FnMut(u64)) {
        while self.current_bytes > 0 {
            let tail_slot = self.tail;
            if tail_slot == NONE_SLOT {
                break;
            }
            if let Some(h) = self.remove_internal(tail_slot) {
                on_evict(h);
            }
        }
    }

    /// Purge entries from tail while `current_bytes > 0` (exact match to `CacheImpl::purge()`).
    pub fn purge(&mut self) -> Vec<u64> {
        let mut evicted = Vec::new();
        self.purge_with_evict(|h| evicted.push(h));
        evicted
    }

    /// Zero-allocation purge of all entries associated with `filter_tag`.
    pub fn purge_by_filter_with_evict(
        &mut self,
        filter_tag: usize,
        mut on_evict: impl FnMut(u64),
    ) {
        let Some(mut cur) = self.filter_heads.remove(&filter_tag) else {
            return;
        };
        while cur != NONE_SLOT {
            let next = match self.slots[cur as usize].as_mut() {
                Some(node) => {
                    let n = node.filter_next;
                    node.filter_tag = 0;
                    node.filter_prev = NONE_SLOT;
                    node.filter_next = NONE_SLOT;
                    n
                }
                None => NONE_SLOT,
            };
            if let Some(h) = self.remove_internal(cur) {
                on_evict(h);
            }
            cur = next;
        }
    }

    /// Purge all entries associated with `filter_tag` (exact match to `CacheImpl::purgeByImageFilter`).
    pub fn purge_by_filter(&mut self, filter_tag: usize) -> Vec<u64> {
        let mut evicted = Vec::new();
        self.purge_by_filter_with_evict(filter_tag, |h| evicted.push(h));
        evicted
    }

    /// Remove all entries (for destructor cleanup).
    pub fn clear_all(&mut self) -> Vec<u64> {
        let mut evicted = Vec::new();
        while self.tail != NONE_SLOT {
            let tail_slot = self.tail;
            if let Some(h) = self.remove_internal(tail_slot) {
                evicted.push(h);
            }
        }
        evicted
    }

    #[inline]
    fn filter_list_add(&mut self, filter_tag: usize, slot: u32) {
        let old_head = self.filter_heads.insert(filter_tag, slot).unwrap_or(NONE_SLOT);
        if let Some(node) = self.slots[slot as usize].as_mut() {
            node.filter_prev = NONE_SLOT;
            node.filter_next = old_head;
        }
        if old_head != NONE_SLOT {
            if let Some(h_node) = self.slots[old_head as usize].as_mut() {
                h_node.filter_prev = slot;
            }
        }
    }

    #[inline]
    fn filter_list_remove(&mut self, filter_tag: usize, prev: u32, next: u32) {
        if prev != NONE_SLOT {
            if let Some(p_node) = self.slots[prev as usize].as_mut() {
                p_node.filter_next = next;
            }
        } else if next != NONE_SLOT {
            self.filter_heads.insert(filter_tag, next);
        } else {
            self.filter_heads.remove(&filter_tag);
        }
        if next != NONE_SLOT {
            if let Some(n_node) = self.slots[next as usize].as_mut() {
                n_node.filter_prev = prev;
            }
        }
    }

    fn lru_add_to_head(&mut self, slot: u32) {
        let old_head = self.head;
        if let Some(node) = self.slots[slot as usize].as_mut() {
            node.prev = NONE_SLOT;
            node.next = old_head;
        }
        if old_head != NONE_SLOT {
            if let Some(h_node) = self.slots[old_head as usize].as_mut() {
                h_node.prev = slot;
            }
        } else {
            self.tail = slot;
        }
        self.head = slot;
    }

    fn lru_remove(&mut self, slot: u32) {
        let (prev, next) = match self.slots[slot as usize].as_ref() {
            Some(n) => (n.prev, n.next),
            None => return,
        };
        if prev != NONE_SLOT {
            if let Some(p_node) = self.slots[prev as usize].as_mut() {
                p_node.next = next;
            }
        } else {
            self.head = next;
        }
        if next != NONE_SLOT {
            if let Some(n_node) = self.slots[next as usize].as_mut() {
                n_node.prev = prev;
            }
        } else {
            self.tail = prev;
        }
        if let Some(node) = self.slots[slot as usize].as_mut() {
            node.prev = NONE_SLOT;
            node.next = NONE_SLOT;
        }
    }

    fn remove_internal(&mut self, slot: u32) -> Option<u64> {
        self.lru_remove(slot);
        let node = self.slots[slot as usize].take()?;
        if node.filter_tag != 0 {
            self.filter_list_remove(node.filter_tag, node.filter_prev, node.filter_next);
        }
        self.current_bytes = self.current_bytes.saturating_sub(node.bytes);
        self.lookup.remove(&node.key);
        self.free_slots.push(slot);
        Some(node.entry_handle)
    }
}
