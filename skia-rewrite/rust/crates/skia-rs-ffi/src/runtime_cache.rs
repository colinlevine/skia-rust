//! C++/Rust FFI boundary for `skia-rs-runtime-cache` (Phase 6A.4).
//!
//! Covers all 7 upstream C++ files:
//! - `src/lazy/SkDiscardableMemoryPool.cpp`
//! - `src/ports/SkDiscardableMemory_none.cpp`
//! - `src/core/SkCachedData.cpp`
//! - `src/core/SkResourceCache.cpp`
//! - `src/core/SkSynchronizedResourceCache.cpp`
//! - `src/core/SkYUVPlanesCache.cpp`
//! - `src/core/SkCompressedDataUtils.cpp`
//!
//! All exported C types use the unique `RuntimeCache*` prefix so
//! `tools/gen_ffi_headers` has zero global type-name collisions.

use core::ffi::c_void;
use core::ptr;
use core::slice;
use std::sync::Arc;

use skia_rs_runtime_cache::cached_data::CachedDataState;
use skia_rs_runtime_cache::checksum;
use skia_rs_runtime_cache::compressed_data::{self, TextureCompressionType};
use skia_rs_runtime_cache::discardable_pool::{DiscardableBlock, DiscardableMemoryPool};
use skia_rs_runtime_cache::resource_cache::ResourceCache;

// ============================================================================
// Exported opaque handles & #[repr(C)] types (`RuntimeCache*` prefix)
// ============================================================================

/// Opaque handle to a Rust `Arc<DiscardableMemoryPool>`.
pub struct RuntimeCacheDiscardablePool;

/// Opaque handle to a Rust `DiscardableBlock`.
pub struct RuntimeCacheDiscardableBlock;

/// Opaque handle to a Rust `ResourceCache`.
pub struct RuntimeCacheResourceCache;

/// Mirrors the mutable ref/cache/lock fields of `SkCachedData`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeCacheCachedDataState {
    pub ref_cnt: i32,
    pub in_cache: bool,
    pub is_locked: bool,
}

/// Decision returned by `skia_rs_runtime_cache_cached_data_ref`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeCacheCachedDataRefResult {
    pub should_lock: bool,
    pub already_in_cache: bool,
}

/// Decision returned by `skia_rs_runtime_cache_cached_data_unref`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeCacheCachedDataUnrefResult {
    pub should_unlock: bool,
    pub should_delete: bool,
    pub not_in_cache: bool,
}

/// Decision returned by `skia_rs_runtime_cache_cached_data_unlock`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeCacheCachedDataUnlockResult {
    pub was_locked: bool,
    pub should_unlock_discardable: bool,
}

/// Budget and usage counters mirrored back into `SkResourceCache`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeCacheResourceStats {
    pub total_bytes_used: usize,
    pub total_byte_limit: usize,
    pub single_allocation_byte_limit: usize,
    pub count: i32,
}

/// Mirrors `SkTextureCompressionType`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeCacheCompressionType {
    None = 0,
    Etc2Rgb8Unorm = 1,
    Bc1Rgb8Unorm = 2,
    Bc1Rgba8Unorm = 3,
}

impl From<RuntimeCacheCompressionType> for TextureCompressionType {
    #[inline]
    fn from(v: RuntimeCacheCompressionType) -> Self {
        match v {
            RuntimeCacheCompressionType::None => Self::None,
            RuntimeCacheCompressionType::Etc2Rgb8Unorm => Self::Etc2Rgb8Unorm,
            RuntimeCacheCompressionType::Bc1Rgb8Unorm => Self::Bc1Rgb8Unorm,
            RuntimeCacheCompressionType::Bc1Rgba8Unorm => Self::Bc1Rgba8Unorm,
        }
    }
}

// ============================================================================
// 1 & 2. SkDiscardableMemoryPool + SkDiscardableMemory_none
// ============================================================================

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

/// Uninitialized heap buffer allocated via C `malloc`/`free`.
///
/// Eliminates `vec.resize(bytes, 0)` zero-fill / page faults on multi-MB
/// decoded bitmaps and blur masks before overwrite. All LRU, budget, and
/// state-machine logic remains in `#![forbid(unsafe_code)]`
/// `skia_rs_runtime_cache::discardable_pool`, which drops evicted `RawMallocBuf`
/// instances after releasing its pool mutex.
struct RawMallocBuf {
    ptr: *mut c_void,
}

// SAFETY: `RawMallocBuf` exclusively owns its `malloc` allocation; moving it
// between the pool and a `DiscardableBlock` transfers ownership without aliasing.
unsafe impl Send for RawMallocBuf {}

impl RawMallocBuf {
    #[inline]
    unsafe fn alloc_canfail(bytes: usize) -> Option<Self> {
        let alloc_bytes = bytes.max(1);
        let ptr = malloc(alloc_bytes);
        if ptr.is_null() {
            None
        } else {
            Some(Self { ptr })
        }
    }

    #[inline]
    fn as_ptr(&self) -> *mut c_void {
        self.ptr
    }
}

impl Drop for RawMallocBuf {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { free(self.ptr) };
            self.ptr = ptr::null_mut();
        }
    }
}

type FfiDiscardablePool = DiscardableMemoryPool<RawMallocBuf>;
type FfiDiscardableBlock = DiscardableBlock<RawMallocBuf>;

/// Creates a new `DiscardableMemoryPool` with the given RAM `budget` in bytes.
#[no_mangle]
pub extern "C" fn skia_rs_runtime_cache_discardable_pool_new(
    budget: usize,
) -> *mut RuntimeCacheDiscardablePool {
    let boxed = Box::new(FfiDiscardablePool::new_with_storage(budget));
    Box::into_raw(boxed) as *mut RuntimeCacheDiscardablePool
}

/// Destroys a `RuntimeCacheDiscardablePool` handle (the underlying `Arc` stays
/// alive until all outstanding blocks are freed).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_free(
    pool: *mut RuntimeCacheDiscardablePool,
) {
    if !pool.is_null() {
        drop(Box::from_raw(pool as *mut Arc<FfiDiscardablePool>));
    }
}

/// Allocates and locks a new discardable block of `bytes` bytes from `pool`.
/// On success, writes the locked data pointer into `*out_data` (if non-null)
/// and returns a non-null block handle. Returns null on allocation failure.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_create(
    pool: *mut RuntimeCacheDiscardablePool,
    bytes: usize,
    out_data: *mut *mut c_void,
) -> *mut RuntimeCacheDiscardableBlock {
    if !out_data.is_null() {
        *out_data = ptr::null_mut();
    }
    if pool.is_null() {
        return ptr::null_mut();
    }
    let Some(buf) = RawMallocBuf::alloc_canfail(bytes) else {
        return ptr::null_mut();
    };
    let data_ptr = buf.as_ptr();
    let arc_pool = &*(pool as *const Arc<FfiDiscardablePool>);
    let block = arc_pool.create_with_buf(bytes, buf);
    if !out_data.is_null() {
        *out_data = data_ptr;
    }
    Box::into_raw(Box::new(block)) as *mut RuntimeCacheDiscardableBlock
}

/// Returns total bytes currently resident in `pool`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_get_ram_used(
    pool: *const RuntimeCacheDiscardablePool,
) -> usize {
    if pool.is_null() {
        return 0;
    }
    (*(pool as *const Arc<FfiDiscardablePool>)).get_ram_used()
}

/// Updates the RAM budget of `pool` and purges unlocked blocks if over budget.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_set_ram_budget(
    pool: *mut RuntimeCacheDiscardablePool,
    budget: usize,
) {
    if !pool.is_null() {
        (*(pool as *const Arc<FfiDiscardablePool>)).set_ram_budget(budget);
    }
}

/// Returns the current RAM budget of `pool`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_get_ram_budget(
    pool: *const RuntimeCacheDiscardablePool,
) -> usize {
    if pool.is_null() {
        return 0;
    }
    (*(pool as *const Arc<FfiDiscardablePool>)).get_ram_budget()
}

/// Purges all unlocked blocks in `pool`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_dump(
    pool: *mut RuntimeCacheDiscardablePool,
) {
    if !pool.is_null() {
        (*(pool as *const Arc<FfiDiscardablePool>)).dump_pool();
    }
}

/// Returns the number of successful `lock()` calls recorded by `pool`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_get_cache_hits(
    pool: *const RuntimeCacheDiscardablePool,
) -> i32 {
    if pool.is_null() {
        return 0;
    }
    (*(pool as *const Arc<FfiDiscardablePool>)).get_cache_hits()
}

/// Returns the number of failed `lock()` calls recorded by `pool`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_get_cache_misses(
    pool: *const RuntimeCacheDiscardablePool,
) -> i32 {
    if pool.is_null() {
        return 0;
    }
    (*(pool as *const Arc<FfiDiscardablePool>)).get_cache_misses()
}

/// Resets cache hit and miss counters on `pool` to zero.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_pool_reset_cache_stats(
    pool: *mut RuntimeCacheDiscardablePool,
) {
    if !pool.is_null() {
        (*(pool as *const Arc<FfiDiscardablePool>)).reset_cache_hits_and_misses();
    }
}

/// Destroys a `RuntimeCacheDiscardableBlock`, removing it from its owning pool.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_block_free(
    block: *mut RuntimeCacheDiscardableBlock,
) {
    if !block.is_null() {
        drop(Box::from_raw(block as *mut FfiDiscardableBlock));
    }
}

/// Attempts to lock `block`. On success, writes the buffer pointer into
/// `*out_data` (if non-null) and returns `true`; otherwise returns `false`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_block_lock(
    block: *mut RuntimeCacheDiscardableBlock,
    out_data: *mut *mut c_void,
) -> bool {
    if !out_data.is_null() {
        *out_data = ptr::null_mut();
    }
    if block.is_null() {
        return false;
    }
    let blk = &mut *(block as *mut FfiDiscardableBlock);
    if blk.lock() {
        if !out_data.is_null() {
            *out_data = blk.buf().map_or(ptr::null_mut(), RawMallocBuf::as_ptr);
        }
        true
    } else {
        false
    }
}

/// Unlocks `block`, returning its buffer to the pool so it may be purged.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_discardable_block_unlock(
    block: *mut RuntimeCacheDiscardableBlock,
) {
    if !block.is_null() {
        (*(block as *mut FfiDiscardableBlock)).unlock();
    }
}

// ============================================================================
// 3. SkCachedData state machine
// ============================================================================

/// Executes `SkCachedData::inMutexRef(from_cache)` state transition.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_cached_data_ref(
    state: *mut RuntimeCacheCachedDataState,
    from_cache: bool,
) -> RuntimeCacheCachedDataRefResult {
    if state.is_null() {
        return RuntimeCacheCachedDataRefResult {
            should_lock: false,
            already_in_cache: false,
        };
    }
    let raw = &mut *state;
    let mut s = CachedDataState {
        ref_cnt: raw.ref_cnt,
        in_cache: raw.in_cache,
        is_locked: raw.is_locked,
    };
    let res = s.step_ref(from_cache);
    raw.ref_cnt = s.ref_cnt;
    raw.in_cache = s.in_cache;
    raw.is_locked = s.is_locked;
    RuntimeCacheCachedDataRefResult {
        should_lock: res.should_lock,
        already_in_cache: res.already_in_cache,
    }
}

/// Executes `SkCachedData::inMutexUnref(from_cache)` state transition.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_cached_data_unref(
    state: *mut RuntimeCacheCachedDataState,
    from_cache: bool,
) -> RuntimeCacheCachedDataUnrefResult {
    if state.is_null() {
        return RuntimeCacheCachedDataUnrefResult {
            should_unlock: false,
            should_delete: false,
            not_in_cache: false,
        };
    }
    let raw = &mut *state;
    let mut s = CachedDataState {
        ref_cnt: raw.ref_cnt,
        in_cache: raw.in_cache,
        is_locked: raw.is_locked,
    };
    let res = s.step_unref(from_cache);
    raw.ref_cnt = s.ref_cnt;
    raw.in_cache = s.in_cache;
    raw.is_locked = s.is_locked;
    RuntimeCacheCachedDataUnrefResult {
        should_unlock: res.should_unlock,
        should_delete: res.should_delete,
        not_in_cache: res.not_in_cache,
    }
}

/// Executes `SkCachedData::inMutexLock` state transition (`!is_locked -> is_locked`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_cached_data_lock(
    state: *mut RuntimeCacheCachedDataState,
) -> bool {
    if state.is_null() {
        return false;
    }
    let raw = &mut *state;
    let mut s = CachedDataState {
        ref_cnt: raw.ref_cnt,
        in_cache: raw.in_cache,
        is_locked: raw.is_locked,
    };
    let valid = s.step_lock();
    raw.is_locked = s.is_locked;
    valid
}

/// Executes `SkCachedData::inMutexUnlock` state transition (`is_locked -> !is_locked`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_cached_data_unlock(
    state: *mut RuntimeCacheCachedDataState,
    had_data: bool,
) -> RuntimeCacheCachedDataUnlockResult {
    if state.is_null() {
        return RuntimeCacheCachedDataUnlockResult {
            was_locked: false,
            should_unlock_discardable: false,
        };
    }
    let raw = &mut *state;
    let mut s = CachedDataState {
        ref_cnt: raw.ref_cnt,
        in_cache: raw.in_cache,
        is_locked: raw.is_locked,
    };
    let res = s.step_unlock(had_data);
    raw.is_locked = s.is_locked;
    RuntimeCacheCachedDataUnlockResult {
        was_locked: res.was_locked,
        should_unlock_discardable: res.should_unlock_discardable,
    }
}

/// Verifies `SkCachedData::validate()` invariants.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_cached_data_validate(
    state: *const RuntimeCacheCachedDataState,
    is_malloc: bool,
    data_matches_malloc: bool,
    data_is_null: bool,
) -> bool {
    if state.is_null() {
        return false;
    }
    let raw = &*state;
    let s = CachedDataState {
        ref_cnt: raw.ref_cnt,
        in_cache: raw.in_cache,
        is_locked: raw.is_locked,
    };
    s.validate(is_malloc, data_matches_malloc, data_is_null)
}

// ============================================================================
// 4, 5 & 6. SkResourceCache + SkSynchronizedResourceCache + SkYUVPlanesCache
// ============================================================================

/// Computes Skia's wyhash32 over `word_count` native-endian `u32` words
/// (matching `SkChecksum::Hash32(words, word_count * 4)`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_hash32_words(
    words: *const u32,
    word_count: usize,
) -> u32 {
    let slice = if words.is_null() || word_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(words, word_count)
    };
    checksum::hash32_words(slice, 0)
}

/// Allocates a new Rust `ResourceCache`.
#[no_mangle]
pub extern "C" fn skia_rs_runtime_cache_resource_cache_new(
    has_discardable_factory: bool,
    byte_limit: usize,
    discardable_count_limit: i32,
) -> *mut RuntimeCacheResourceCache {
    let boxed = Box::new(ResourceCache::new(
        has_discardable_factory,
        byte_limit,
        discardable_count_limit,
    ));
    Box::into_raw(boxed) as *mut RuntimeCacheResourceCache
}

/// Frees a `RuntimeCacheResourceCache` handle.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_free(
    cache: *mut RuntimeCacheResourceCache,
) {
    if !cache.is_null() {
        drop(Box::from_raw(cache as *mut ResourceCache));
    }
}

/// Clears all entries in `cache`, invoking `delete_rec` on every stored `Rec*`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_clear(
    cache: *mut RuntimeCacheResourceCache,
    delete_rec: Option<unsafe extern "C" fn(*mut c_void)>,
) {
    if cache.is_null() {
        return;
    }
    let rc = &mut *(cache as *mut ResourceCache);
    rc.clear(|rec| {
        if let Some(f) = delete_rec {
            f(rec as *mut c_void);
        }
    });
}

/// Returns current budget/usage statistics for `cache`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_stats(
    cache: *const RuntimeCacheResourceCache,
) -> RuntimeCacheResourceStats {
    if cache.is_null() {
        return RuntimeCacheResourceStats {
            total_bytes_used: 0,
            total_byte_limit: 0,
            single_allocation_byte_limit: 0,
            count: 0,
        };
    }
    let s = (*(cache as *const ResourceCache)).stats();
    RuntimeCacheResourceStats {
        total_bytes_used: s.total_bytes_used,
        total_byte_limit: s.total_byte_limit,
        single_allocation_byte_limit: s.single_allocation_byte_limit,
        count: s.count,
    }
}

/// Looks up `key_words` in `cache`, promoting on valid hit or purging on stale hit.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_find(
    cache: *mut RuntimeCacheResourceCache,
    key_words: *const u32,
    key_word_count: usize,
    visitor: Option<unsafe extern "C" fn(*const c_void, *mut c_void) -> bool>,
    visitor_ctx: *mut c_void,
    can_be_purged: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    delete_rec: Option<unsafe extern "C" fn(*mut c_void)>,
) -> bool {
    if cache.is_null() || key_words.is_null() || key_word_count == 0 {
        return false;
    }
    let rc = &mut *(cache as *mut ResourceCache);
    let words = slice::from_raw_parts(key_words, key_word_count);
    rc.find(
        words,
        |rec| match visitor {
            Some(f) => f(rec as *const c_void, visitor_ctx),
            None => false,
        },
        |rec| match can_be_purged {
            Some(f) => f(rec as *mut c_void),
            None => true,
        },
        |rec| {
            if let Some(f) = delete_rec {
                f(rec as *mut c_void);
            }
        },
    )
}

/// Inserts `rec` into `cache` following Skia's duplicate-key and purge policy.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_add(
    cache: *mut RuntimeCacheResourceCache,
    key_words: *const u32,
    key_word_count: usize,
    shared_id: u64,
    bytes_used: usize,
    rec: *mut c_void,
    payload: *mut c_void,
    can_be_purged: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    post_add_install: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    delete_rec: Option<unsafe extern "C" fn(*mut c_void)>,
) {
    if cache.is_null() || key_words.is_null() || key_word_count == 0 {
        return;
    }
    let rc = &mut *(cache as *mut ResourceCache);
    let words = slice::from_raw_parts(key_words, key_word_count);
    rc.add(
        words,
        shared_id,
        bytes_used,
        rec as usize,
        |r| match can_be_purged {
            Some(f) => f(r as *mut c_void),
            None => true,
        },
        |r| {
            if let Some(f) = post_add_install {
                f(r as *mut c_void, payload);
            }
        },
        |r| {
            if let Some(f) = delete_rec {
                f(r as *mut c_void);
            }
        },
    );
}

/// Purges purgeable entries from LRU tail until under budget (or all if `force_purge`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_purge_as_needed(
    cache: *mut RuntimeCacheResourceCache,
    force_purge: bool,
    can_be_purged: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    delete_rec: Option<unsafe extern "C" fn(*mut c_void)>,
) {
    if cache.is_null() {
        return;
    }
    let rc = &mut *(cache as *mut ResourceCache);
    rc.purge_as_needed(
        force_purge,
        |r| match can_be_purged {
            Some(f) => f(r as *mut c_void),
            None => true,
        },
        |r| {
            if let Some(f) = delete_rec {
                f(r as *mut c_void);
            }
        },
    );
}

/// Purges all purgeable entries matching a non-zero `shared_id`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_purge_shared_id(
    cache: *mut RuntimeCacheResourceCache,
    shared_id: u64,
    can_be_purged: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    delete_rec: Option<unsafe extern "C" fn(*mut c_void)>,
) {
    if cache.is_null() {
        return;
    }
    let rc = &mut *(cache as *mut ResourceCache);
    rc.purge_shared_id(
        shared_id,
        |r| match can_be_purged {
            Some(f) => f(r as *mut c_void),
            None => true,
        },
        |r| {
            if let Some(f) = delete_rec {
                f(r as *mut c_void);
            }
        },
    );
}

/// Visits every entry in `cache` from LRU tail to MRU head.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_visit_all(
    cache: *const RuntimeCacheResourceCache,
    visitor: Option<unsafe extern "C" fn(*const c_void, *mut c_void)>,
    visitor_ctx: *mut c_void,
) {
    if cache.is_null() {
        return;
    }
    let Some(f) = visitor else {
        return;
    };
    let rc = &*(cache as *const ResourceCache);
    rc.visit_all(|r| {
        f(r as *const c_void, visitor_ctx);
    });
}

/// Sets the total byte limit on `cache`, purging if lowered, and returns previous limit.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_set_total_byte_limit(
    cache: *mut RuntimeCacheResourceCache,
    new_limit: usize,
    can_be_purged: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    delete_rec: Option<unsafe extern "C" fn(*mut c_void)>,
) -> usize {
    if cache.is_null() {
        return 0;
    }
    let rc = &mut *(cache as *mut ResourceCache);
    rc.set_total_byte_limit(
        new_limit,
        |r| match can_be_purged {
            Some(f) => f(r as *mut c_void),
            None => true,
        },
        |r| {
            if let Some(f) = delete_rec {
                f(r as *mut c_void);
            }
        },
    )
}

/// Sets the single-allocation byte limit and returns the previous value.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_set_single_allocation_byte_limit(
    cache: *mut RuntimeCacheResourceCache,
    new_limit: usize,
) -> usize {
    if cache.is_null() {
        return 0;
    }
    (*(cache as *mut ResourceCache)).set_single_allocation_byte_limit(new_limit)
}

/// Returns the configured single-allocation byte limit.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_get_single_allocation_byte_limit(
    cache: *const RuntimeCacheResourceCache,
) -> usize {
    if cache.is_null() {
        return 0;
    }
    (*(cache as *const ResourceCache)).single_allocation_byte_limit()
}

/// Returns the effective single-allocation byte limit (capped to total budget when non-discardable).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_get_effective_single_allocation_byte_limit(
    cache: *const RuntimeCacheResourceCache,
) -> usize {
    if cache.is_null() {
        return 0;
    }
    (*(cache as *const ResourceCache)).effective_single_allocation_byte_limit()
}

/// Validates internal LRU and hash table invariants of `cache`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_resource_cache_validate(
    cache: *const RuntimeCacheResourceCache,
) -> bool {
    if cache.is_null() {
        return false;
    }
    (*(cache as *const ResourceCache)).validate()
}

// ============================================================================
// 7. SkCompressedDataUtils
// ============================================================================

/// Returns byte size of a single compressed block for `compression`.
#[no_mangle]
pub extern "C" fn skia_rs_runtime_cache_compressed_block_size(
    compression: RuntimeCacheCompressionType,
) -> usize {
    compressed_data::compressed_block_size(compression.into())
}

/// Computes compressed data size and optional per-mip offsets (matching `SkCompressedDataSize`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_compressed_data_size(
    compression: RuntimeCacheCompressionType,
    width: i32,
    height: i32,
    mipmapped: bool,
    out_mip_offsets: *mut usize,
    out_mip_offsets_cap: usize,
    out_mip_count: *mut usize,
) -> usize {
    let mut offsets_opt = if !out_mip_offsets.is_null() && out_mip_offsets_cap > 0 {
        Some(slice::from_raw_parts_mut(
            out_mip_offsets,
            out_mip_offsets_cap,
        ))
    } else {
        None
    };
    let (total, count) = compressed_data::compressed_data_size_into_slice(
        compression.into(),
        width,
        height,
        mipmapped,
        offsets_opt.as_deref_mut(),
    );
    if !out_mip_count.is_null() {
        *out_mip_count = count;
    }
    total
}

/// Returns total compressed format data size (matching `SkCompressedFormatDataSize`).
#[no_mangle]
pub extern "C" fn skia_rs_runtime_cache_compressed_format_data_size(
    compression: RuntimeCacheCompressionType,
    width: i32,
    height: i32,
    mipmapped: bool,
) -> usize {
    compressed_data::compressed_format_data_size(compression.into(), width, height, mipmapped)
}

/// Decompresses ETC2_RGB8_UNORM, BC1_RGB8_UNORM, or BC1_RGBA8_UNORM into `dst_pixels`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_cache_decompress(
    compression: RuntimeCacheCompressionType,
    src: *const u8,
    src_len: usize,
    width: i32,
    height: i32,
    dst_pixels: *mut u8,
    dst_len: usize,
    dst_row_bytes: usize,
    dst_width: i32,
    dst_height: i32,
    pmcolor_is_bgra: bool,
) -> bool {
    let src_slice = if src.is_null() || src_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(src, src_len)
    };
    let dst_slice = if dst_pixels.is_null() || dst_len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(dst_pixels, dst_len)
    };
    compressed_data::decompress(
        compression.into(),
        src_slice,
        width,
        height,
        dst_slice,
        dst_row_bytes,
        dst_width,
        dst_height,
        pmcolor_is_bgra,
    )
}
