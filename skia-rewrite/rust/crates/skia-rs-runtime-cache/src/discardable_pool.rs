//! Safe Rust port of `src/lazy/SkDiscardableMemoryPool.cpp` and
//! `src/ports/SkDiscardableMemory_none.cpp`.
//!
//! Manages a thread-safe pool of discardable memory blocks with a configurable
//! RAM budget, an O(1) doubly-linked LRU purge list, and lock/unlock/purge
//! lifecycle semantics matching upstream Skia bit-for-bit.
//!
//! Ownership model (zero unsafe code, zero aliasing):
//! - While a `DiscardableBlock` is **locked**, it exclusively owns its
//!   `Box<[u8]>` backing buffer; the pool slot records `locked = true` and
//!   tracks its byte usage and LRU list links, and `dump_down_to` never
//!   evicts locked slots.
//! - On `unlock()`, the block transfers its `Box<[u8]>` back into the pool
//!   slot, marks `locked = false`, and runs `dump_down_to(budget)` from the
//!   LRU tail to evict unlocked blocks until `used <= budget`.
//! - On `lock()`, the pool checks whether the slot still holds `Some(buf)`.
//!   If purged (`None`), increments `cache_misses` and returns `false`.
//!   Otherwise takes `buf` back out, marks `locked = true`, moves the slot to
//!   the MRU head, increments `cache_hits`, and returns `true`.

use std::sync::{Arc, Mutex, OnceLock};

/// Default global discardable memory pool budget (128 MiB), matching
/// `SK_DEFAULT_GLOBAL_DISCARDABLE_MEMORY_POOL_SIZE`.
pub const DEFAULT_GLOBAL_DISCARDABLE_MEMORY_POOL_SIZE: usize = 128 * 1024 * 1024;

struct BlockSlot {
    /// Holds the backing bytes while unlocked and not purged.
    /// `None` while locked (owned by `DiscardableBlock`) or after purge.
    data: Option<Box<[u8]>>,
    bytes: usize,
    locked: bool,
    in_list: bool,
    prev: Option<usize>,
    next: Option<usize>,
}

struct PoolInner {
    budget: usize,
    used: usize,
    cache_hits: i32,
    cache_misses: i32,
    slots: Vec<BlockSlot>,
    free_list: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
}

impl PoolInner {
    fn new(budget: usize) -> Self {
        Self {
            budget,
            used: 0,
            cache_hits: 0,
            cache_misses: 0,
            slots: Vec::new(),
            free_list: Vec::new(),
            head: None,
            tail: None,
        }
    }

    fn alloc_slot(&mut self, bytes: usize) -> usize {
        if let Some(id) = self.free_list.pop() {
            self.slots[id] = BlockSlot {
                data: None,
                bytes,
                locked: true,
                in_list: false,
                prev: None,
                next: None,
            };
            id
        } else {
            let id = self.slots.len();
            self.slots.push(BlockSlot {
                data: None,
                bytes,
                locked: true,
                in_list: false,
                prev: None,
                next: None,
            });
            id
        }
    }

    fn list_add_to_head(&mut self, id: usize) {
        debug_assert!(!self.slots[id].in_list);
        let old_head = self.head;
        self.slots[id].prev = None;
        self.slots[id].next = old_head;
        self.slots[id].in_list = true;
        if let Some(h) = old_head {
            self.slots[h].prev = Some(id);
        } else {
            self.tail = Some(id);
        }
        self.head = Some(id);
    }

    fn list_remove(&mut self, id: usize) {
        debug_assert!(self.slots[id].in_list);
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
        self.slots[id].in_list = false;
    }

    /// Evicts unlocked blocks starting from the LRU tail until `used <= budget`.
    fn dump_down_to(&mut self, budget: usize) {
        if self.used <= budget {
            return;
        }
        let mut cur = self.tail;
        while self.used > budget {
            let Some(id) = cur else {
                break;
            };
            let prev = self.slots[id].prev;
            if !self.slots[id].locked {
                debug_assert!(self.slots[id].data.is_some());
                self.slots[id].data = None;
                let bytes = self.slots[id].bytes;
                debug_assert!(self.used >= bytes);
                self.used -= bytes;
                self.list_remove(id);
            }
            cur = prev;
        }
    }

    #[cfg(test)]
    fn validate(&self) {
        let mut sum = 0usize;
        let mut forward_count = 0usize;
        let mut cur = self.head;
        let mut prev_expected = None;
        while let Some(id) = cur {
            let slot = &self.slots[id];
            assert!(slot.in_list);
            assert_eq!(slot.prev, prev_expected);
            if slot.locked {
                assert!(slot.data.is_none());
            } else {
                assert!(slot.data.is_some());
            }
            sum += slot.bytes;
            forward_count += 1;
            prev_expected = Some(id);
            cur = slot.next;
        }
        assert_eq!(self.tail, prev_expected);
        assert_eq!(self.used, sum);

        let mut backward_count = 0usize;
        let mut cur = self.tail;
        let mut next_expected = None;
        while let Some(id) = cur {
            let slot = &self.slots[id];
            assert_eq!(slot.next, next_expected);
            backward_count += 1;
            next_expected = Some(id);
            cur = slot.prev;
        }
        assert_eq!(self.head, next_expected);
        assert_eq!(forward_count, backward_count);
    }
}

/// Thread-safe discardable memory pool matching `SkDiscardableMemoryPool`.
pub struct DiscardableMemoryPool {
    inner: Mutex<PoolInner>,
}

impl DiscardableMemoryPool {
    /// Creates a new pool with the specified RAM `budget` in bytes.
    pub fn new(budget: usize) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(PoolInner::new(budget)),
        })
    }

    /// Allocates and locks a new discardable block of `bytes` bytes.
    /// Returns `None` if memory allocation fails (matching `sk_malloc_canfail`).
    pub fn create(self: &Arc<Self>, bytes: usize) -> Option<DiscardableBlock> {
        let mut vec = Vec::<u8>::new();
        if vec.try_reserve_exact(bytes).is_err() {
            return None;
        }
        vec.resize(bytes, 0);
        let boxed = vec.into_boxed_slice();

        let slot_id = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let id = inner.alloc_slot(bytes);
            inner.list_add_to_head(id);
            inner.used += bytes;
            let budget = inner.budget;
            inner.dump_down_to(budget);
            id
        };

        Some(DiscardableBlock {
            pool: Arc::clone(self),
            slot_id,
            locked: true,
            buf: Some(boxed),
            bytes,
        })
    }

    /// Returns the number of bytes currently held in the pool (locked + unlocked non-purged).
    pub fn get_ram_used(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.used
    }

    /// Updates the pool RAM budget and immediately evicts unlocked blocks if over budget.
    pub fn set_ram_budget(&self, budget: usize) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.budget = budget;
        inner.dump_down_to(budget);
    }

    /// Returns the current RAM budget in bytes.
    pub fn get_ram_budget(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.budget
    }

    /// Purges all unlocked blocks in the pool.
    pub fn dump_pool(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.dump_down_to(0);
    }

    /// Number of successful `lock()` calls (matches `SK_LAZY_CACHE_STATS`).
    pub fn get_cache_hits(&self) -> i32 {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.cache_hits
    }

    /// Number of failed `lock()` calls (matches `SK_LAZY_CACHE_STATS`).
    pub fn get_cache_misses(&self) -> i32 {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.cache_misses
    }

    /// Resets hit/miss statistics to zero.
    pub fn reset_cache_hits_and_misses(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.cache_hits = 0;
        inner.cache_misses = 0;
    }

    fn lock_slot(&self, slot_id: usize) -> Option<Box<[u8]>> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(buf) = inner.slots[slot_id].data.take() else {
            inner.cache_misses += 1;
            return None;
        };
        inner.slots[slot_id].locked = true;
        inner.list_remove(slot_id);
        inner.list_add_to_head(slot_id);
        inner.cache_hits += 1;
        Some(buf)
    }

    fn unlock_slot(&self, slot_id: usize, buf: Box<[u8]>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.slots[slot_id].data = Some(buf);
        inner.slots[slot_id].locked = false;
        let budget = inner.budget;
        inner.dump_down_to(budget);
    }

    fn remove_slot(&self, slot_id: usize) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.slots[slot_id].in_list {
            let bytes = inner.slots[slot_id].bytes;
            debug_assert!(inner.used >= bytes);
            inner.used -= bytes;
            inner.list_remove(slot_id);
        }
        inner.slots[slot_id].data = None;
        inner.slots[slot_id].locked = false;
        inner.slots[slot_id].bytes = 0;
        inner.free_list.push(slot_id);
    }

    #[cfg(test)]
    pub(crate) fn validate(&self) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.validate();
    }
}

/// Returns a reference to the process-wide global discardable memory pool
/// (matching `SkGetGlobalDiscardableMemoryPool()`).
pub fn global_discardable_memory_pool() -> &'static Arc<DiscardableMemoryPool> {
    static GLOBAL: OnceLock<Arc<DiscardableMemoryPool>> = OnceLock::new();
    GLOBAL.get_or_init(|| DiscardableMemoryPool::new(DEFAULT_GLOBAL_DISCARDABLE_MEMORY_POOL_SIZE))
}

/// Convenience helper matching `SkDiscardableMemory::Create(bytes)` from
/// `SkDiscardableMemory_none.cpp`.
pub fn create_global_discardable_memory(bytes: usize) -> Option<DiscardableBlock> {
    global_discardable_memory_pool().create(bytes)
}

/// Individual discardable memory allocation belonging to a `DiscardableMemoryPool`.
pub struct DiscardableBlock {
    pool: Arc<DiscardableMemoryPool>,
    slot_id: usize,
    locked: bool,
    buf: Option<Box<[u8]>>,
    bytes: usize,
}

impl DiscardableBlock {
    /// Attempts to lock the block. Returns `true` if the backing memory is still
    /// resident; returns `false` if it was purged while unlocked.
    pub fn lock(&mut self) -> bool {
        debug_assert!(!self.locked);
        if self.locked {
            return true;
        }
        if let Some(buf) = self.pool.lock_slot(self.slot_id) {
            self.buf = Some(buf);
            self.locked = true;
            true
        } else {
            false
        }
    }

    /// Unlocks the block so the pool may purge it if over budget.
    pub fn unlock(&mut self) {
        debug_assert!(self.locked);
        if !self.locked {
            return;
        }
        self.locked = false;
        if let Some(buf) = self.buf.take() {
            self.pool.unlock_slot(self.slot_id, buf);
        }
    }

    /// Returns whether the block is currently locked.
    #[inline]
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Returns the requested byte size of this block.
    #[inline]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Returns an immutable view of the backing bytes if currently locked.
    #[inline]
    pub fn data(&self) -> Option<&[u8]> {
        if self.locked {
            self.buf.as_deref()
        } else {
            None
        }
    }

    /// Returns a mutable view of the backing bytes if currently locked.
    #[inline]
    pub fn data_mut(&mut self) -> Option<&mut [u8]> {
        if self.locked {
            self.buf.as_deref_mut()
        } else {
            None
        }
    }
}

impl Drop for DiscardableBlock {
    fn drop(&mut self) {
        // Drop local buffer (if caller violated contract and dropped while locked)
        // before returning the slot to the pool.
        self.buf = None;
        self.pool.remove_slot(self.slot_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn skia_discardable_memory_pool_test_parity() {
        // Mirrors Skia's DEF_TEST(DiscardableMemoryPool).
        let pool = DiscardableMemoryPool::new(1);
        pool.set_ram_budget(3);
        assert_eq!(pool.get_ram_used(), 0);
        assert_eq!(pool.get_ram_budget(), 3);

        let mut dm1 = pool.create(100).unwrap();
        assert!(dm1.data().is_some());
        assert_eq!(pool.get_ram_used(), 100);
        pool.validate();
        dm1.unlock();
        assert_eq!(pool.get_ram_used(), 0);
        assert!(!dm1.lock());
        assert_eq!(pool.get_cache_misses(), 1);
        assert_eq!(pool.get_cache_hits(), 0);
        pool.validate();

        let mut dm2 = pool.create(200).unwrap();
        assert_eq!(pool.get_ram_used(), 200);
        pool.set_ram_budget(400);
        dm2.unlock();
        assert_eq!(pool.get_ram_used(), 200);
        assert!(dm2.lock());
        assert_eq!(pool.get_cache_hits(), 1);
        dm2.unlock();
        pool.dump_pool();
        assert!(!dm2.lock());
        assert_eq!(pool.get_ram_used(), 0);
        assert_eq!(pool.get_cache_misses(), 2);
        pool.validate();

        pool.reset_cache_hits_and_misses();
        assert_eq!(pool.get_cache_hits(), 0);
        assert_eq!(pool.get_cache_misses(), 0);
    }

    #[test]
    fn data_persists_across_unlock_and_relock() {
        let pool = DiscardableMemoryPool::new(1024);
        let msg = b"HELLO, WORLD!";
        let mut dm = pool.create(msg.len()).unwrap();
        dm.data_mut().unwrap().copy_from_slice(msg);
        dm.unlock();
        assert!(dm.data().is_none());
        assert!(dm.lock());
        assert_eq!(dm.data().unwrap(), msg);
        dm.unlock();
        drop(dm);
        assert_eq!(pool.get_ram_used(), 0);
        pool.validate();
    }

    #[test]
    fn lru_eviction_order_and_locked_pinning() {
        let pool = DiscardableMemoryPool::new(200);

        // Allocate A (100), B (100). Order MRU->LRU: [B, A].
        let mut a = pool.create(100).unwrap();
        a.data_mut().unwrap().fill(0xAA);
        let mut b = pool.create(100).unwrap();
        b.data_mut().unwrap().fill(0xBB);
        a.unlock();
        b.unlock();
        assert_eq!(pool.get_ram_used(), 200);

        // Re-lock A -> moves A to MRU head: [A, B]. Unlock A again.
        assert!(a.lock());
        assert_eq!(a.data().unwrap()[0], 0xAA);
        a.unlock();

        // Allocate C (100) -> used becomes 300 > 200, should evict LRU (B), keep A & C!
        let mut c = pool.create(100).unwrap();
        c.data_mut().unwrap().fill(0xCC);
        assert_eq!(pool.get_ram_used(), 200);
        pool.validate();

        assert!(!b.lock()); // B was LRU -> purged
        assert!(a.lock()); // A was MRU -> survived!
        assert_eq!(a.data().unwrap()[0], 0xAA);

        // Now both A and C are locked (200 bytes). Lower budget to 50: neither can be purged!
        pool.set_ram_budget(50);
        assert_eq!(pool.get_ram_used(), 200);

        // Unlock C -> exceeds 50 so C is immediately purged, A remains locked (100 bytes).
        c.unlock();
        assert_eq!(pool.get_ram_used(), 100);
        assert!(!c.lock());

        a.unlock();
        assert_eq!(pool.get_ram_used(), 0);
        assert!(!a.lock());
        pool.validate();
    }

    #[test]
    fn drop_unpurged_unlocked_block_frees_ram_and_recycles_slot() {
        let pool = DiscardableMemoryPool::new(1000);
        for _ in 0..16 {
            let mut b = pool.create(64).unwrap();
            b.unlock();
            assert_eq!(pool.get_ram_used(), 64);
            drop(b);
            assert_eq!(pool.get_ram_used(), 0);
        }
        pool.validate();
    }

    #[test]
    fn allocation_failure_returns_none() {
        let pool = DiscardableMemoryPool::new(1024);
        assert!(pool.create(usize::MAX / 2).is_none());
        assert_eq!(pool.get_ram_used(), 0);
    }

    #[test]
    fn concurrent_pool_stress() {
        let pool = DiscardableMemoryPool::new(4096);
        let mut handles = Vec::new();
        for tid in 0..4u8 {
            let p = Arc::clone(&pool);
            handles.push(thread::spawn(move || {
                for iter in 0..50u8 {
                    let mut b = p.create(512).unwrap();
                    b.data_mut().unwrap().fill(tid ^ iter);
                    b.unlock();
                    if b.lock() {
                        assert!(b.data().unwrap().iter().all(|&x| x == (tid ^ iter)));
                        b.unlock();
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(pool.get_ram_used(), 0);
        pool.validate();
    }

    #[test]
    fn global_pool_smoke() {
        let mut dm = create_global_discardable_memory(32).unwrap();
        dm.data_mut().unwrap().fill(0x55);
        dm.unlock();
    }
}
