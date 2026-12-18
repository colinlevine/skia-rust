//! Safe Rust port of `src/lazy/SkDiscardableMemoryPool.cpp` and
//! `src/ports/SkDiscardableMemory_none.cpp`.
//!
//! Manages a thread-safe pool of discardable memory blocks with a configurable
//! RAM budget, an O(1) doubly-linked LRU purge list, and lock/unlock/purge
//! lifecycle semantics matching upstream Skia bit-for-bit.
//!
//! Ownership model (zero unsafe code, zero aliasing):
//! - While a `DiscardableBlock` is **locked**, it exclusively owns its backing
//!   buffer `B` (default `Box<[u8]>`, or an uninitialized `malloc` buffer when
//!   driven from the FFI boundary); the pool slot records `locked = true` and
//!   tracks its byte usage and LRU list links, and `dump_down_to` never
//!   evicts locked slots.
//! - On `unlock()`, the block transfers its buffer back into the pool slot,
//!   marks `locked = false`, and runs `dump_down_to(budget)` from the LRU tail
//!   to evict unlocked blocks until `used <= budget`.
//! - All evicted or removed buffers are collected and dropped **after** the
//!   pool mutex is released so `free()`/`munmap()` syscalls never contend with
//!   other threads accessing the pool.
//! - On `lock()`, the pool checks whether the slot still holds `Some(buf)`.
//!   If purged (`None`), increments `cache_misses` and returns `false`.
//!   Otherwise takes `buf` back out, marks `locked = true`, moves the slot to
//!   the MRU head, increments `cache_hits`, and returns `true`.

use std::sync::{Arc, Mutex, OnceLock};

/// Default global discardable memory pool budget (128 MiB), matching
/// `SK_DEFAULT_GLOBAL_DISCARDABLE_MEMORY_POOL_SIZE`.
pub const DEFAULT_GLOBAL_DISCARDABLE_MEMORY_POOL_SIZE: usize = 128 * 1024 * 1024;

/// Inline-first collection of evicted buffers to be dropped after releasing
/// the pool mutex, avoiding heap allocation when 0 or 1 buffer is evicted.
struct EvictedBufs<B> {
    first: Option<B>,
    rest: Vec<B>,
}

impl<B> EvictedBufs<B> {
    #[inline]
    fn new() -> Self {
        Self {
            first: None,
            rest: Vec::new(),
        }
    }

    #[inline]
    fn push(&mut self, buf: B) {
        if self.first.is_none() {
            self.first = Some(buf);
        } else {
            self.rest.push(buf);
        }
    }
}

struct BlockSlot<B> {
    /// Holds the backing buffer while unlocked and not purged.
    /// `None` while locked (owned by `DiscardableBlock`) or after purge.
    data: Option<B>,
    bytes: usize,
    locked: bool,
    in_list: bool,
    prev: Option<usize>,
    next: Option<usize>,
}

struct PoolInner<B> {
    budget: usize,
    used: usize,
    cache_hits: i32,
    cache_misses: i32,
    slots: Vec<BlockSlot<B>>,
    free_list: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
}

impl<B> PoolInner<B> {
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

    /// Evicts unlocked blocks starting from the LRU tail until `used <= budget`,
    /// returning the evicted buffers so callers drop them after unlocking the mutex.
    fn dump_down_to(&mut self, budget: usize) -> EvictedBufs<B> {
        let mut evicted = EvictedBufs::new();
        if self.used <= budget {
            return evicted;
        }
        let mut cur = self.tail;
        while self.used > budget {
            let Some(id) = cur else {
                break;
            };
            let prev = self.slots[id].prev;
            if !self.slots[id].locked {
                debug_assert!(self.slots[id].data.is_some());
                if let Some(buf) = self.slots[id].data.take() {
                    evicted.push(buf);
                }
                let bytes = self.slots[id].bytes;
                debug_assert!(self.used >= bytes);
                self.used -= bytes;
                self.list_remove(id);
            }
            cur = prev;
        }
        evicted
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
///
/// Generic over the backing buffer type `B` (defaulting to `Box<[u8]>`) so the
/// FFI layer can back blocks with uninitialized `malloc` buffers while all LRU,
/// budget, and state-machine logic remains 100% `#![forbid(unsafe_code)]`.
pub struct DiscardableMemoryPool<B = Box<[u8]>> {
    inner: Mutex<PoolInner<B>>,
}

impl<B> DiscardableMemoryPool<B> {
    /// Creates a new pool with the specified RAM `budget` in bytes for custom storage `B`.
    pub fn new_with_storage(budget: usize) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(PoolInner::new(budget)),
        })
    }

    /// Registers a caller-allocated buffer `buf` representing `bytes` bytes as a
    /// new locked discardable block, evicting unlocked LRU blocks if over budget
    /// and dropping evicted buffers after releasing the pool mutex.
    pub fn create_with_buf(self: &Arc<Self>, bytes: usize, buf: B) -> DiscardableBlock<B> {
        let (slot_id, evicted) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let id = inner.alloc_slot(bytes);
            inner.list_add_to_head(id);
            inner.used += bytes;
            let budget = inner.budget;
            let evicted = inner.dump_down_to(budget);
            (id, evicted)
        };
        drop(evicted);

        DiscardableBlock {
            pool: Arc::clone(self),
            slot_id,
            locked: true,
            buf: Some(buf),
            bytes,
        }
    }

    /// Returns the number of bytes currently held in the pool (locked + unlocked non-purged).
    pub fn get_ram_used(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.used
    }

    /// Updates the pool RAM budget and immediately evicts unlocked blocks if over budget.
    pub fn set_ram_budget(&self, budget: usize) {
        let evicted = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.budget = budget;
            inner.dump_down_to(budget)
        };
        drop(evicted);
    }

    /// Returns the current RAM budget in bytes.
    pub fn get_ram_budget(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.budget
    }

    /// Purges all unlocked blocks in the pool.
    pub fn dump_pool(&self) {
        let evicted = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.dump_down_to(0)
        };
        drop(evicted);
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

    fn lock_slot(&self, slot_id: usize) -> Option<B> {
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

    fn unlock_slot(&self, slot_id: usize, buf: B) {
        let evicted = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.slots[slot_id].data = Some(buf);
            inner.slots[slot_id].locked = false;
            let budget = inner.budget;
            inner.dump_down_to(budget)
        };
        drop(evicted);
    }

    fn remove_slot(&self, slot_id: usize) {
        let removed = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.slots[slot_id].in_list {
                let bytes = inner.slots[slot_id].bytes;
                debug_assert!(inner.used >= bytes);
                inner.used -= bytes;
                inner.list_remove(slot_id);
            }
            let old = inner.slots[slot_id].data.take();
            inner.slots[slot_id].locked = false;
            inner.slots[slot_id].bytes = 0;
            inner.free_list.push(slot_id);
            old
        };
        drop(removed);
    }

    #[cfg(test)]
    pub(crate) fn validate(&self) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.validate();
    }
}

impl DiscardableMemoryPool<Box<[u8]>> {
    /// Creates a new pool with the specified RAM `budget` in bytes.
    pub fn new(budget: usize) -> Arc<Self> {
        Self::new_with_storage(budget)
    }

    /// Allocates and locks a new discardable block of `bytes` bytes.
    /// Returns `None` if memory allocation fails (matching `sk_malloc_canfail`).
    pub fn create(self: &Arc<Self>, bytes: usize) -> Option<DiscardableBlock<Box<[u8]>>> {
        let mut vec = Vec::<u8>::new();
        if vec.try_reserve_exact(bytes).is_err() {
            return None;
        }
        vec.resize(bytes, 0);
        let boxed = vec.into_boxed_slice();
        Some(self.create_with_buf(bytes, boxed))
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
pub struct DiscardableBlock<B = Box<[u8]>> {
    pool: Arc<DiscardableMemoryPool<B>>,
    slot_id: usize,
    locked: bool,
    buf: Option<B>,
    bytes: usize,
}

impl<B> DiscardableBlock<B> {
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

    /// Returns an immutable reference to the backing buffer if currently locked.
    #[inline]
    pub fn buf(&self) -> Option<&B> {
        if self.locked {
            self.buf.as_ref()
        } else {
            None
        }
    }

    /// Returns a mutable reference to the backing buffer if currently locked.
    #[inline]
    pub fn buf_mut(&mut self) -> Option<&mut B> {
        if self.locked {
            self.buf.as_mut()
        } else {
            None
        }
    }
}

impl DiscardableBlock<Box<[u8]>> {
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

impl<B> Drop for DiscardableBlock<B> {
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

    #[test]
    fn evicted_and_removed_buffers_drop_outside_pool_mutex() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct ReentrantDropBuf {
            pool: Arc<DiscardableMemoryPool<ReentrantDropBuf>>,
            drops: Arc<AtomicUsize>,
        }

        impl Drop for ReentrantDropBuf {
            fn drop(&mut self) {
                // Re-acquiring the pool mutex inside `Drop` would deadlock if
                // the buffer were ever dropped while holding the pool mutex.
                let _ = self.pool.get_ram_used();
                self.drops.fetch_add(1, Ordering::SeqCst);
            }
        }

        let drops = Arc::new(AtomicUsize::new(0));
        let pool: Arc<DiscardableMemoryPool<ReentrantDropBuf>> =
            DiscardableMemoryPool::new_with_storage(150);

        let make_buf = || ReentrantDropBuf {
            pool: Arc::clone(&pool),
            drops: Arc::clone(&drops),
        };

        // 1. Eviction triggered by `create_with_buf`
        let mut a = pool.create_with_buf(100, make_buf());
        a.unlock();
        let mut b = pool.create_with_buf(100, make_buf());
        assert_eq!(drops.load(Ordering::SeqCst), 1);

        // 2. Eviction triggered by `unlock` after lowering budget
        pool.set_ram_budget(50);
        b.unlock();
        assert_eq!(drops.load(Ordering::SeqCst), 2);

        // 3. Eviction triggered by `set_ram_budget` and `dump_pool`
        pool.set_ram_budget(300);
        let mut c = pool.create_with_buf(100, make_buf());
        let mut d = pool.create_with_buf(100, make_buf());
        c.unlock();
        d.unlock();
        pool.set_ram_budget(100);
        assert_eq!(drops.load(Ordering::SeqCst), 3);
        pool.dump_pool();
        assert_eq!(drops.load(Ordering::SeqCst), 4);

        // 4. Removal triggered by dropping an unlocked resident block
        pool.set_ram_budget(300);
        let mut e = pool.create_with_buf(100, make_buf());
        e.unlock();
        drop(e);
        assert_eq!(drops.load(Ordering::SeqCst), 5);
        pool.validate();
    }
}
