//! Safe Rust thread-local pool attachment state matching `src/sksl/SkSLPool.cpp`.

use std::cell::Cell;

thread_local! {
    /// Holds the active `SkSL::MemoryPool*` handle (as an opaque `usize`, `0` = none)
    /// attached to the current thread, replacing `static thread_local MemoryPool* sMemPool`.
    static THREAD_LOCAL_POOL: Cell<usize> = const { Cell::new(0) };
}

/// Returns the currently attached pool handle (`0` if none is attached).
#[inline]
pub fn get_thread_local_pool() -> usize {
    THREAD_LOCAL_POOL.with(|cell| cell.get())
}

/// Returns `true` if a pool is currently attached to this thread (`Pool::IsAttached()`).
#[inline]
pub fn is_attached() -> bool {
    get_thread_local_pool() != 0
}

/// Attaches `pool_handle` to the current thread.
///
/// Returns `true` if attachment succeeded cleanly (no pool was previously attached),
/// or `false` if a pool was already attached (matching `SkASSERT(sMemPool == nullptr)`).
#[inline]
pub fn attach_to_thread(pool_handle: usize) -> bool {
    THREAD_LOCAL_POOL.with(|cell| {
        let ok = cell.get() == 0;
        cell.set(pool_handle);
        ok
    })
}

/// Detaches `pool_handle` from the current thread.
///
/// Returns `true` if `pool_handle` matched the currently attached pool (matching
/// `SkASSERT(sMemPool == fMemPool.get())`), and resets TLS to `0`.
#[inline]
pub fn detach_from_thread(pool_handle: usize) -> bool {
    THREAD_LOCAL_POOL.with(|cell| {
        let ok = cell.get() == pool_handle;
        cell.set(0);
        ok
    })
}

/// Called from `Pool::~Pool()`: if `pool_handle` is still attached to the current thread,
/// detaches it and returns `true` (so the caller can trigger `SkDEBUGFAIL`).
#[inline]
pub fn on_pool_destroy(pool_handle: usize) -> bool {
    THREAD_LOCAL_POOL.with(|cell| {
        if cell.get() == pool_handle && pool_handle != 0 {
            cell.set(0);
            true
        } else {
            false
        }
    })
}
