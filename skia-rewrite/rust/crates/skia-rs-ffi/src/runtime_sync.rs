//! C++/Rust FFI boundary for `skia-rs-runtime-sync` (Phase 6A.2).
//!
//! Covers:
//! - `SkSpinlock`
//! - `SkSemaphore`
//! - `SkSharedMutex` (both `SK_DEBUG` and release fast-path)
//! - `SkThreadID`
//! - `SkTime`
//! - `SkCpu`
//! - `SkExecutor` / `SkExecutors`
//! - `SkTaskGroup`
//! - `SkIDChangeListener`
//! - `SkSharedState`

use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, AtomicU8};
use skia_rs_runtime_sync::cpu;
use skia_rs_runtime_sync::executor::{num_cores, QueueOrder, ThreadPool, WorkItem};
use skia_rs_runtime_sync::id_change_listener::{dispatch_changed, prune_deregistered_shuffle};
use skia_rs_runtime_sync::semaphore::try_wait_atomic;
use skia_rs_runtime_sync::shared_mutex::{
    fast_acquire, fast_acquire_shared, fast_release, fast_release_shared, DebugSharedMutex,
    SharedMutexStatus,
};
use skia_rs_runtime_sync::shared_state::SharedStateConfig;
use skia_rs_runtime_sync::spinlock::contended_acquire_u8;
use skia_rs_runtime_sync::task_group;
use skia_rs_runtime_sync::thread_id::current_thread_id;
use skia_rs_runtime_sync::time::get_nsecs;

/// Opaque handle to a platform blocking semaphore (`sem_t` on Linux, `OsSemaphore` elsewhere).
pub struct RuntimeSyncSemaphore;

#[cfg(target_os = "linux")]
mod os_sem {
    use core::cell::UnsafeCell;
    use core::ffi::{c_int, c_uint, c_void};

    const EINTR: c_int = 4;

    extern "C" {
        fn sem_init(sem: *mut c_void, pshared: c_int, value: c_uint) -> c_int;
        fn sem_destroy(sem: *mut c_void) -> c_int;
        fn sem_post(sem: *mut c_void) -> c_int;
        fn sem_wait(sem: *mut c_void) -> c_int;
        fn sem_trywait(sem: *mut c_void) -> c_int;
        fn __errno_location() -> *mut c_int;
    }

    /// Heap-boxed POSIX `sem_t` backing `RuntimeSyncSemaphore` on Linux,
    /// matching upstream `SkSemaphore::OSSemaphore` 1:1 (single atomic futex word,
    /// avoiding `Mutex + Condvar` double-futex lock convoys).
    ///
    /// `sizeof(sem_t)` is 32 bytes (align 8) on 64-bit Linux and 16 bytes (align 4)
    /// on 32-bit Linux. Allocating 64 bytes (`[u64; 8]`, align 8) is strictly larger
    /// on all Linux targets and matches a 64-byte cache line.
    #[repr(C, align(8))]
    pub struct PlatformSemaphore {
        storage: UnsafeCell<[u64; 8]>,
    }

    // SAFETY: POSIX `sem_t` is thread-safe for concurrent `sem_post` / `sem_wait`.
    unsafe impl Send for PlatformSemaphore {}
    unsafe impl Sync for PlatformSemaphore {}

    impl PlatformSemaphore {
        /// Allocates and initializes the `sem_t` in-place on the heap so it is never moved
        /// after `sem_init` (moving an initialized `sem_t` is UB in POSIX).
        pub fn new_boxed(initial_count: i32) -> Box<Self> {
            let boxed = Box::new(Self {
                storage: UnsafeCell::new([0u64; 8]),
            });
            let count = if initial_count > 0 {
                initial_count as c_uint
            } else {
                0
            };
            // SAFETY: `boxed` is at its final heap address; `storage` is 64 bytes, 8-byte aligned.
            unsafe {
                let rc = sem_init(boxed.storage.get() as *mut c_void, 0, count);
                debug_assert_eq!(rc, 0);
            }
            boxed
        }

        #[inline]
        pub fn signal(&self, n: i32) {
            let mut remaining = n;
            while remaining > 0 {
                // SAFETY: `self.storage` holds an initialized `sem_t`.
                unsafe {
                    sem_post(self.storage.get() as *mut c_void);
                }
                remaining -= 1;
            }
        }

        #[inline]
        pub fn wait(&self) {
            // Retry on signal interruption (`EINTR`), matching `SkSemaphore.cpp`.
            loop {
                // SAFETY: `self.storage` holds an initialized `sem_t`.
                let rc = unsafe { sem_wait(self.storage.get() as *mut c_void) };
                if rc == 0 {
                    return;
                }
                // SAFETY: `__errno_location()` returns a valid thread-local `errno` pointer.
                if unsafe { *__errno_location() } != EINTR {
                    return;
                }
            }
        }

        #[inline]
        #[allow(dead_code)]
        pub fn try_wait(&self) -> bool {
            // SAFETY: `self.storage` holds an initialized `sem_t`.
            unsafe { sem_trywait(self.storage.get() as *mut c_void) == 0 }
        }
    }

    impl Drop for PlatformSemaphore {
        fn drop(&mut self) {
            // SAFETY: `self.storage` was initialized by `sem_init` in `new_boxed`
            // and is destroyed exactly once when the heap box is freed.
            unsafe {
                sem_destroy(self.storage.get() as *mut c_void);
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod os_sem {
    use skia_rs_runtime_sync::semaphore::OsSemaphore;

    pub struct PlatformSemaphore(OsSemaphore);

    impl PlatformSemaphore {
        pub fn new_boxed(initial_count: i32) -> Box<Self> {
            Box::new(Self(OsSemaphore::new(initial_count)))
        }

        #[inline]
        pub fn signal(&self, n: i32) {
            self.0.signal(n);
        }

        #[inline]
        pub fn wait(&self) {
            self.0.wait();
        }

        #[inline]
        #[allow(dead_code)]
        pub fn try_wait(&self) -> bool {
            self.0.try_wait()
        }
    }
}

/// Opaque handle to a Rust `DebugSharedMutex` (used under `SK_DEBUG`).
pub struct RuntimeSyncSharedMutex;

/// Opaque handle to a Rust `ThreadPool`.
pub struct RuntimeSyncThreadPool;

/// Status codes returned by debug `SkSharedMutex` operations.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeSyncSharedMutexStatus {
    Ok = 0,
    AlreadyHoldsShared = 1,
    AlreadyHoldsExclusive = 2,
    NotHeldExclusive = 3,
    AlreadyWaitingShared = 4,
    NotHeldShared = 5,
}

impl From<SharedMutexStatus> for RuntimeSyncSharedMutexStatus {
    fn from(s: SharedMutexStatus) -> Self {
        match s {
            SharedMutexStatus::Ok => Self::Ok,
            SharedMutexStatus::AlreadyHoldsShared => Self::AlreadyHoldsShared,
            SharedMutexStatus::AlreadyHoldsExclusive => Self::AlreadyHoldsExclusive,
            SharedMutexStatus::NotHeldExclusive => Self::NotHeldExclusive,
            SharedMutexStatus::AlreadyWaitingShared => Self::AlreadyWaitingShared,
            SharedMutexStatus::NotHeldShared => Self::NotHeldShared,
        }
    }
}

/// Queue scheduling order for `RuntimeSyncThreadPool`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeSyncQueueOrder {
    Fifo = 0,
    Lifo = 1,
}

/// Shared cache budget configuration mirroring `SkContextOptions` cache fields.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeSyncSharedStateConfig {
    pub typeface_cache_count_limit: i32,
    pub font_cache_count_limit: i32,
    pub font_cache_limit: usize,
    pub resource_cache_total_byte_limit: usize,
    pub resource_cache_single_allocation_byte_limit: usize,
}

// ============================================================================
// 1. SkSpinlock
// ============================================================================

/// Contended spin-acquire on a 1-byte atomic lock flag (`std::atomic<bool>`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_spinlock_contended_acquire(locked: *mut u8) {
    if locked.is_null() {
        return;
    }
    let atomic = AtomicU8::from_ptr(locked);
    contended_acquire_u8(atomic);
}

// ============================================================================
// 2. SkSemaphore
// ============================================================================

/// Allocates a new platform blocking semaphore with `initial_count`.
#[no_mangle]
pub extern "C" fn skia_rs_runtime_sync_semaphore_new(
    initial_count: i32,
) -> *mut RuntimeSyncSemaphore {
    let boxed = os_sem::PlatformSemaphore::new_boxed(initial_count);
    Box::into_raw(boxed) as *mut RuntimeSyncSemaphore
}

/// Destroys a `RuntimeSyncSemaphore` previously created by `skia_rs_runtime_sync_semaphore_new`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_semaphore_free(sem: *mut RuntimeSyncSemaphore) {
    if !sem.is_null() {
        drop(Box::from_raw(sem as *mut os_sem::PlatformSemaphore));
    }
}

/// Posts `n` permits to the semaphore, waking up to `n` blocked waiters.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_semaphore_signal(
    sem: *mut RuntimeSyncSemaphore,
    n: i32,
) {
    if !sem.is_null() {
        (*(sem as *const os_sem::PlatformSemaphore)).signal(n);
    }
}

/// Blocks until a permit is available on the semaphore and consumes one permit.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_semaphore_wait(sem: *mut RuntimeSyncSemaphore) {
    if !sem.is_null() {
        (*(sem as *const os_sem::PlatformSemaphore)).wait();
    }
}

/// Fast-path `try_wait()` on `SkSemaphore::fCount` (`std::atomic<int>`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_semaphore_try_wait_atomic(
    count: *mut i32,
) -> bool {
    if count.is_null() {
        return false;
    }
    let atomic = AtomicI32::from_ptr(count);
    try_wait_atomic(atomic)
}

// ============================================================================
// 3. SkSharedMutex
// ============================================================================

/// Allocates a new debug shared mutex (`SK_DEBUG` mode).
#[no_mangle]
pub extern "C" fn skia_rs_runtime_sync_shared_mutex_new() -> *mut RuntimeSyncSharedMutex {
    let boxed = Box::new(DebugSharedMutex::new());
    Box::into_raw(boxed) as *mut RuntimeSyncSharedMutex
}

/// Destroys a `RuntimeSyncSharedMutex`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_free(mu: *mut RuntimeSyncSharedMutex) {
    if !mu.is_null() {
        drop(Box::from_raw(mu as *mut DebugSharedMutex));
    }
}

/// Debug-mode exclusive acquire.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_acquire(
    mu: *mut RuntimeSyncSharedMutex,
    thread_id: i64,
) -> RuntimeSyncSharedMutexStatus {
    if mu.is_null() {
        return RuntimeSyncSharedMutexStatus::NotHeldExclusive;
    }
    (*(mu as *const DebugSharedMutex)).acquire(thread_id).into()
}

/// Debug-mode exclusive release.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_release(
    mu: *mut RuntimeSyncSharedMutex,
    thread_id: i64,
) -> RuntimeSyncSharedMutexStatus {
    if mu.is_null() {
        return RuntimeSyncSharedMutexStatus::NotHeldExclusive;
    }
    (*(mu as *const DebugSharedMutex)).release(thread_id).into()
}

/// Debug-mode check whether `thread_id` holds the exclusive lock.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_is_held(
    mu: *const RuntimeSyncSharedMutex,
    thread_id: i64,
) -> bool {
    if mu.is_null() {
        return false;
    }
    (*(mu as *const DebugSharedMutex)).is_held(thread_id)
}

/// Debug-mode shared acquire.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_acquire_shared(
    mu: *mut RuntimeSyncSharedMutex,
    thread_id: i64,
) -> RuntimeSyncSharedMutexStatus {
    if mu.is_null() {
        return RuntimeSyncSharedMutexStatus::NotHeldShared;
    }
    (*(mu as *const DebugSharedMutex))
        .acquire_shared(thread_id)
        .into()
}

/// Debug-mode shared release.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_release_shared(
    mu: *mut RuntimeSyncSharedMutex,
    thread_id: i64,
) -> RuntimeSyncSharedMutexStatus {
    if mu.is_null() {
        return RuntimeSyncSharedMutexStatus::NotHeldShared;
    }
    (*(mu as *const DebugSharedMutex))
        .release_shared(thread_id)
        .into()
}

/// Debug-mode check whether `thread_id` holds a shared lock.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_is_held_shared(
    mu: *const RuntimeSyncSharedMutex,
    thread_id: i64,
) -> bool {
    if mu.is_null() {
        return false;
    }
    (*(mu as *const DebugSharedMutex)).is_held_shared(thread_id)
}

/// Release-mode `SkSharedMutex::acquire()` atomic transition on `fQueueCounts`.
/// Returns `true` if caller must wait on `fExclusiveQueue`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_fast_acquire(
    queue_counts: *mut i32,
) -> bool {
    if queue_counts.is_null() {
        return false;
    }
    let atomic = AtomicI32::from_ptr(queue_counts);
    fast_acquire(atomic)
}

/// Release-mode `SkSharedMutex::release()` atomic transition on `fQueueCounts`.
/// Returns `> 0` (signal `fSharedQueue` N times), `-1` (signal `fExclusiveQueue` once), or `0`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_fast_release(
    queue_counts: *mut i32,
) -> i32 {
    if queue_counts.is_null() {
        return 0;
    }
    let atomic = AtomicI32::from_ptr(queue_counts);
    fast_release(atomic)
}

/// Release-mode `SkSharedMutex::acquireShared()` atomic transition on `fQueueCounts`.
/// Returns `true` if caller must wait on `fSharedQueue`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_fast_acquire_shared(
    queue_counts: *mut i32,
) -> bool {
    if queue_counts.is_null() {
        return false;
    }
    let atomic = AtomicI32::from_ptr(queue_counts);
    fast_acquire_shared(atomic)
}

/// Release-mode `SkSharedMutex::releaseShared()` atomic transition on `fQueueCounts`.
/// Returns `true` if caller must signal `fExclusiveQueue` once.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_mutex_fast_release_shared(
    queue_counts: *mut i32,
) -> bool {
    if queue_counts.is_null() {
        return false;
    }
    let atomic = AtomicI32::from_ptr(queue_counts);
    fast_release_shared(atomic)
}

// ============================================================================
// 4. SkThreadID
// ============================================================================

/// Returns a stable, non-zero unique identifier for the current OS thread.
#[no_mangle]
pub extern "C" fn skia_rs_runtime_sync_get_thread_id() -> i64 {
    current_thread_id()
}

// ============================================================================
// 5. SkTime
// ============================================================================

/// Returns a monotonic timestamp in nanoseconds (`SkTime::GetNSecs()`).
#[no_mangle]
pub extern "C" fn skia_rs_runtime_sync_time_get_nsecs() -> f64 {
    get_nsecs()
}

// ============================================================================
// 6. SkCpu
// ============================================================================

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
unsafe fn read_xcr0() -> u64 {
    let eax: u32;
    let edx: u32;
    core::arch::asm!(
        "xgetbv",
        in("ecx") 0u32,
        lateout("eax") eax,
        lateout("edx") edx,
        options(nomem, nostack, preserves_flags),
    );
    ((edx as u64) << 32) | (eax as u64)
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn detect_host_cpu_features() -> u32 {
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::{__cpuid, __cpuid_count};
    #[cfg(target_arch = "x86")]
    use core::arch::x86::{__cpuid, __cpuid_count};

    // SAFETY: CPUID is universally available on x86_64 and modern x86;
    // XGETBV is only invoked after verifying XSAVE + OSXSAVE in leaf 1 ECX.
    unsafe {
        let l0 = __cpuid(0);
        let vendor = [l0.eax, l0.ebx, l0.ecx, l0.edx];

        let l1 = __cpuid(1);
        let leaf1 = [l1.eax, l1.ebx, l1.ecx, l1.edx];

        let has_xsave = (leaf1[2] & (cpu::CPUID_XSAVE | cpu::CPUID_OSXSAVE))
            == (cpu::CPUID_XSAVE | cpu::CPUID_OSXSAVE);
        let xcr0 = if has_xsave { Some(read_xcr0()) } else { None };

        let leaf7 = if vendor[0] >= 7 {
            let l7 = __cpuid_count(7, 0);
            [l7.eax, l7.ebx, l7.ecx, l7.edx]
        } else {
            [0u32; 4]
        };

        cpu::decode_x86_cpuid_features(vendor, leaf1, leaf7, xcr0)
    }
}

#[cfg(all(target_arch = "loongarch64", target_os = "linux"))]
fn detect_host_cpu_features() -> u32 {
    extern "C" {
        fn getauxval(kind: core::ffi::c_ulong) -> core::ffi::c_ulong;
    }
    const AT_HWCAP: core::ffi::c_ulong = 16;
    let hwcap = unsafe { getauxval(AT_HWCAP) } as u64;
    cpu::decode_loongarch_hwcap(hwcap)
}

#[cfg(not(any(
    target_arch = "x86",
    target_arch = "x86_64",
    all(target_arch = "loongarch64", target_os = "linux")
)))]
fn detect_host_cpu_features() -> u32 {
    cpu::detect_runtime_features()
}

/// Detects runtime CPU feature flags matching `SkX64::*` / `SkLoongArch::*`.
#[no_mangle]
pub extern "C" fn skia_rs_runtime_sync_cpu_detect_features() -> u32 {
    detect_host_cpu_features()
}

// ============================================================================
// 7 & 8. SkExecutor / SkExecutors
// ============================================================================

struct FfiWork {
    run_fn: Option<unsafe extern "C" fn(*mut c_void)>,
    drop_fn: Option<unsafe extern "C" fn(*mut c_void)>,
    ctx: *mut c_void,
}

// SAFETY: C++ caller guarantees task payloads submitted to `SkExecutor` are safe
// to move to and run on worker threads.
unsafe impl Send for FfiWork {}

impl WorkItem for FfiWork {
    fn execute(mut self) {
        if let Some(run) = self.run_fn.take() {
            unsafe {
                run(self.ctx);
            }
        }
        // `Drop` runs immediately after `execute`, invoking `drop_fn(self.ctx)` if set.
    }
}

impl Drop for FfiWork {
    fn drop(&mut self) {
        if let Some(drop_fn) = self.drop_fn.take() {
            unsafe {
                drop_fn(self.ctx);
            }
        }
    }
}

/// Returns the number of online logical CPU cores.
#[no_mangle]
pub extern "C" fn skia_rs_runtime_sync_executor_num_cores() -> i32 {
    num_cores() as i32
}

/// Creates a new Rust multi-list FIFO/LIFO thread pool.
#[no_mangle]
pub extern "C" fn skia_rs_runtime_sync_thread_pool_new(
    order: RuntimeSyncQueueOrder,
    num_work_lists: i32,
    threads: i32,
    allow_borrowing: bool,
) -> *mut RuntimeSyncThreadPool {
    let q_order = match order {
        RuntimeSyncQueueOrder::Fifo => QueueOrder::Fifo,
        RuntimeSyncQueueOrder::Lifo => QueueOrder::Lifo,
    };
    let pool = Box::new(ThreadPool::<FfiWork>::new(
        q_order,
        num_work_lists,
        threads,
        allow_borrowing,
    ));
    Box::into_raw(pool) as *mut RuntimeSyncThreadPool
}

/// Shuts down, joins all worker threads, drops any remaining tasks, and frees the pool.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_thread_pool_free(pool: *mut RuntimeSyncThreadPool) {
    if !pool.is_null() {
        drop(Box::from_raw(pool as *mut ThreadPool<FfiWork>));
    }
}

/// Enqueues a work item on the thread pool at priority `work_list` (`0` = highest).
///
/// `drop_fn` (if non-null) is always called exactly once: either after `run_fn` finishes
/// or if the pool shuts down before the work executes.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_thread_pool_add(
    pool: *mut RuntimeSyncThreadPool,
    run_fn: Option<unsafe extern "C" fn(*mut c_void)>,
    drop_fn: Option<unsafe extern "C" fn(*mut c_void)>,
    ctx: *mut c_void,
    work_list: i32,
) {
    let work = FfiWork {
        run_fn,
        drop_fn,
        ctx,
    };
    if pool.is_null() || work.run_fn.is_none() {
        // Drop cleans up `ctx` via `drop_fn` if present.
        drop(work);
        return;
    }
    (*(pool as *const ThreadPool<FfiWork>)).add(work, work_list);
}

/// Attempts to borrow and execute one queued work item on the calling thread.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_thread_pool_borrow(
    pool: *mut RuntimeSyncThreadPool,
) -> bool {
    if pool.is_null() {
        return false;
    }
    (*(pool as *const ThreadPool<FfiWork>)).borrow()
}

// ============================================================================
// 9. SkTaskGroup
// ============================================================================

/// Increments `SkTaskGroup::fPending` before adding work.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_task_group_begin(pending: *mut i32) {
    if pending.is_null() {
        return;
    }
    task_group::begin(AtomicI32::from_ptr(pending));
}

/// Decrements `SkTaskGroup::fPending` after work finishes.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_task_group_finish(pending: *mut i32) {
    if pending.is_null() {
        return;
    }
    task_group::finish(AtomicI32::from_ptr(pending));
}

/// Returns `true` if `SkTaskGroup::fPending == 0` with `Acquire` ordering.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_task_group_is_done(pending: *const i32) -> bool {
    if pending.is_null() {
        return true;
    }
    task_group::is_done(AtomicI32::from_ptr(pending as *mut i32))
}

/// Loops calling `borrow_fn(ctx)` until `SkTaskGroup::fPending == 0`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_task_group_wait(
    pending: *const i32,
    borrow_fn: Option<unsafe extern "C" fn(*mut c_void)>,
    ctx: *mut c_void,
) {
    if pending.is_null() {
        return;
    }
    let atomic = AtomicI32::from_ptr(pending as *mut i32);
    task_group::wait_with_borrow(atomic, || {
        if let Some(borrow) = borrow_fn {
            borrow(ctx);
        }
    });
}

// ============================================================================
// 10. SkIDChangeListener
// ============================================================================

/// Swap-removes deregistered listeners in `0..count`, returning the remaining count.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_id_listener_list_prune(
    count: usize,
    should_deregister: Option<unsafe extern "C" fn(*mut c_void, usize) -> bool>,
    swap_remove: Option<unsafe extern "C" fn(*mut c_void, usize)>,
    ctx: *mut c_void,
) -> usize {
    let (Some(check), Some(remove)) = (should_deregister, swap_remove) else {
        return count;
    };
    prune_deregistered_shuffle(
        count,
        |idx| check(ctx, idx),
        |idx| remove(ctx, idx),
    )
}

/// Notifies all non-deregistered listeners in `0..count`, returning how many were notified.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_id_listener_list_notify(
    count: usize,
    should_deregister: Option<unsafe extern "C" fn(*mut c_void, usize) -> bool>,
    notify_changed: Option<unsafe extern "C" fn(*mut c_void, usize)>,
    ctx: *mut c_void,
) -> usize {
    let (Some(check), Some(notify)) = (should_deregister, notify_changed) else {
        return 0;
    };
    dispatch_changed(
        count,
        |idx| check(ctx, idx),
        |idx| notify(ctx, idx),
    )
}

// ============================================================================
// 11. SkSharedState
// ============================================================================

/// Normalizes a `RuntimeSyncSharedStateConfig` using `skia-rs-runtime-sync`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_sync_shared_state_normalize_config(
    config: *const RuntimeSyncSharedStateConfig,
) -> RuntimeSyncSharedStateConfig {
    let cfg = if config.is_null() {
        SharedStateConfig::default()
    } else {
        let c = *config;
        SharedStateConfig {
            typeface_cache_count_limit: c.typeface_cache_count_limit,
            font_cache_count_limit: c.font_cache_count_limit,
            font_cache_limit: c.font_cache_limit,
            resource_cache_total_byte_limit: c.resource_cache_total_byte_limit,
            resource_cache_single_allocation_byte_limit:
                c.resource_cache_single_allocation_byte_limit,
        }
        .normalize()
    };
    RuntimeSyncSharedStateConfig {
        typeface_cache_count_limit: cfg.typeface_cache_count_limit,
        font_cache_count_limit: cfg.font_cache_count_limit,
        font_cache_limit: cfg.font_cache_limit,
        resource_cache_total_byte_limit: cfg.resource_cache_total_byte_limit,
        resource_cache_single_allocation_byte_limit:
            cfg.resource_cache_single_allocation_byte_limit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::Ordering;

    #[test]
    fn ffi_cpu_detect_and_time_and_thread_id() {
        let features = skia_rs_runtime_sync_cpu_detect_features();
        #[cfg(target_arch = "x86_64")]
        {
            assert_ne!(features & cpu::x64::SSE1, 0);
            assert_ne!(features & cpu::x64::SSE2, 0);
        }
        let _ = features;

        let t1 = skia_rs_runtime_sync_time_get_nsecs();
        let t2 = skia_rs_runtime_sync_time_get_nsecs();
        assert!(t1 > 0.0);
        assert!(t2 >= t1);

        let tid = skia_rs_runtime_sync_get_thread_id();
        assert_ne!(tid, 0);
        assert_eq!(tid, skia_rs_runtime_sync_get_thread_id());
    }

    #[test]
    fn ffi_semaphore_and_spinlock_and_shared_mutex() {
        unsafe {
            let sem = skia_rs_runtime_sync_semaphore_new(0);
            assert!(!sem.is_null());
            skia_rs_runtime_sync_semaphore_signal(sem, 0);
            skia_rs_runtime_sync_semaphore_signal(sem, -3);
            assert!(!(*(sem as *const os_sem::PlatformSemaphore)).try_wait());
            skia_rs_runtime_sync_semaphore_signal(sem, 3);
            assert!((*(sem as *const os_sem::PlatformSemaphore)).try_wait());
            skia_rs_runtime_sync_semaphore_wait(sem);
            skia_rs_runtime_sync_semaphore_wait(sem);
            assert!(!(*(sem as *const os_sem::PlatformSemaphore)).try_wait());
            skia_rs_runtime_sync_semaphore_free(sem);

            let mut count = 1i32;
            assert!(skia_rs_runtime_sync_semaphore_try_wait_atomic(&mut count));
            assert!(!skia_rs_runtime_sync_semaphore_try_wait_atomic(&mut count));

            let mut flag = 0u8;
            skia_rs_runtime_sync_spinlock_contended_acquire(&mut flag);
            assert_eq!(flag, 1);

            let mu = skia_rs_runtime_sync_shared_mutex_new();
            let tid = skia_rs_runtime_sync_get_thread_id();
            assert_eq!(
                skia_rs_runtime_sync_shared_mutex_acquire(mu, tid),
                RuntimeSyncSharedMutexStatus::Ok
            );
            assert!(skia_rs_runtime_sync_shared_mutex_is_held(mu, tid));
            assert_eq!(
                skia_rs_runtime_sync_shared_mutex_release(mu, tid),
                RuntimeSyncSharedMutexStatus::Ok
            );
            skia_rs_runtime_sync_shared_mutex_free(mu);

            let mut q = 0i32;
            assert!(!skia_rs_runtime_sync_shared_mutex_fast_acquire(&mut q));
            assert_eq!(skia_rs_runtime_sync_shared_mutex_fast_release(&mut q), 0);
            assert!(!skia_rs_runtime_sync_shared_mutex_fast_acquire_shared(&mut q));
            assert!(!skia_rs_runtime_sync_shared_mutex_fast_release_shared(&mut q));
        }
    }

    #[test]
    fn ffi_thread_pool_and_task_group() {
        unsafe extern "C" fn run_inc(ctx: *mut c_void) {
            let pair = &*(ctx as *const (&AtomicI32, &AtomicI32));
            pair.0.fetch_add(1, Ordering::Relaxed);
            skia_rs_runtime_sync_task_group_finish(pair.1 as *const AtomicI32 as *mut i32);
        }
        unsafe extern "C" fn borrow_pool(ctx: *mut c_void) {
            skia_rs_runtime_sync_thread_pool_borrow(ctx as *mut RuntimeSyncThreadPool);
        }

        let pool = skia_rs_runtime_sync_thread_pool_new(RuntimeSyncQueueOrder::Fifo, 2, 2, true);
        let counter = AtomicI32::new(0);
        let pending = AtomicI32::new(0);
        let pair: (&AtomicI32, &AtomicI32) = (&counter, &pending);

        unsafe {
            for i in 0..20 {
                skia_rs_runtime_sync_task_group_begin(&pending as *const AtomicI32 as *mut i32);
                skia_rs_runtime_sync_thread_pool_add(
                    pool,
                    Some(run_inc),
                    None,
                    &pair as *const _ as *mut c_void,
                    i % 2,
                );
            }
            skia_rs_runtime_sync_task_group_wait(
                &pending as *const AtomicI32 as *const i32,
                Some(borrow_pool),
                pool as *mut c_void,
            );
            assert!(skia_rs_runtime_sync_task_group_is_done(
                &pending as *const AtomicI32 as *const i32
            ));
            skia_rs_runtime_sync_thread_pool_free(pool);
        }
        assert_eq!(counter.load(Ordering::SeqCst), 20);
    }

    #[test]
    fn ffi_platform_semaphore_multithreaded() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::Arc;
        use std::thread;

        let sem = skia_rs_runtime_sync_semaphore_new(0);
        assert!(!sem.is_null());
        let sem_addr = sem as usize;
        let woken = Arc::new(AtomicUsize::new(0));

        const CONSUMERS: usize = 6;
        const PER_CONSUMER: usize = 200;
        const TOTAL: usize = CONSUMERS * PER_CONSUMER;

        let mut handles = Vec::new();
        for _ in 0..CONSUMERS {
            let woken = Arc::clone(&woken);
            handles.push(thread::spawn(move || {
                let s = sem_addr as *mut RuntimeSyncSemaphore;
                for _ in 0..PER_CONSUMER {
                    unsafe {
                        skia_rs_runtime_sync_semaphore_wait(s);
                    }
                    woken.fetch_add(1, Ordering::Relaxed);
                }
            }));
        }

        let mut sent = 0usize;
        while sent < TOTAL {
            let batch = 7usize.min(TOTAL - sent);
            unsafe {
                skia_rs_runtime_sync_semaphore_signal(sem, batch as i32);
            }
            sent += batch;
        }

        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(woken.load(Ordering::SeqCst), TOTAL);
        unsafe {
            assert!(!(*(sem as *const os_sem::PlatformSemaphore)).try_wait());
            skia_rs_runtime_sync_semaphore_free(sem);
        }
    }
}
