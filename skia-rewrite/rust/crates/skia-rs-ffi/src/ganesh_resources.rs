//! C++/Rust FFI exports for Phase 4A Module P4.6 (`skia-rs-ganesh-resources`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_ganesh_resources`.

use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use skia_rs_ganesh_resources::buffer_pools::{
    self, CpuCacheSlotAction, MakeSpaceAtLeastPlan, MakeSpaceInBlock, RingBufferState,
    RingSuballocateAction, StagingSlicePlan,
};
use skia_rs_ganesh_resources::gpu_resources::{
    self, GpuStatsSnapshot, MipmapStatus, PrepareLevelPlan,
};
use skia_rs_ganesh_resources::proxies::{self, YuvaLocation, YUVA_CHANNEL_COUNT, YUVA_MAX_PLANES};
use skia_rs_ganesh_resources::resource_allocator::{
    self, ActualUse, AddIntervalOutcome, AllowRecycling, AssignStep, BudgetProxyQuery, KeyWords,
    PlanProxyQuery, ResourceAllocator,
};
use skia_rs_ganesh_resources::resource_cache::{
    self, BudgetedType, ResourceCacheState, ResourceCacheStats, TimestampReassign,
    ZeroRefPurgeAction,
};
use skia_rs_ganesh_resources::thread_safe_cache::{
    self, PipelineBuilderStatsSnapshot, ThreadSafeCacheState, ThreadSafeEntryKind,
};
use skia_rs_geometry::{IRect, ISize};
use skia_rs_gpu_shared::backing_fit::BackingFit;
use skia_rs_gpu_shared::data_utils::TextureCompressionType;

// ============================================================================
// Helper: Copy Rust String into C buffer
// ============================================================================

unsafe fn write_str_to_c(s: &str, out_buf: *mut u8, out_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

unsafe fn key_from_raw(words: *const u32, count: usize) -> KeyWords {
    if words.is_null() || count == 0 {
        KeyWords::default()
    } else {
        KeyWords::from_raw(slice::from_raw_parts(words, count))
    }
}

// ============================================================================
// 1. GrResourceAllocator (`src/gpu/ganesh/GrResourceAllocator.cpp`)
// ============================================================================

fn allocator_registry() -> &'static Mutex<HashMap<usize, Box<ResourceAllocator>>> {
    static REG: OnceLock<Mutex<HashMap<usize, Box<ResourceAllocator>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

struct AllocatorLease {
    key: usize,
    alloc: Option<Box<ResourceAllocator>>,
}

impl AllocatorLease {
    fn take(key: usize) -> Self {
        let mut map = allocator_registry().lock().unwrap();
        let alloc = map
            .remove(&key)
            .unwrap_or_else(|| Box::new(ResourceAllocator::new()));
        Self {
            key,
            alloc: Some(alloc),
        }
    }

    fn get_mut(&mut self) -> &mut ResourceAllocator {
        self.alloc.as_mut().unwrap()
    }
}

impl Drop for AllocatorLease {
    fn drop(&mut self) {
        if let Some(alloc) = self.alloc.take() {
            let mut map = allocator_registry().lock().unwrap();
            map.insert(self.key, alloc);
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiPlanProxyQuery {
    pub is_instantiated: bool,
    pub is_lazy: bool,
    pub is_fully_lazy: bool,
    pub is_promise_proxy: bool,
    pub is_render_target_proxy: bool,
    pub unique_key_words: *const u32,
    pub unique_key_count: usize,
    pub scratch_key_words: *const u32,
    pub scratch_key_count: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBudgetProxyQuery {
    pub is_budgeted: bool,
    pub is_instantiated: bool,
    pub is_lazy: bool,
    pub gpu_memory_size: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiAssignStep {
    /// 0 = done, 1 = skip_instantiated, 2 = do_lazy, 3 = instantiate_register
    pub kind: u8,
    pub proxy_handle: usize,
    pub originating_proxy_handle: usize,
    pub existing_surface_handle: usize,
}

pub type FfiQueryProxyFn = unsafe extern "C" fn(ctx: *mut c_void, proxy_handle: usize, out: *mut FfiPlanProxyQuery);
pub type FfiDoLazyFn = unsafe extern "C" fn(ctx: *mut c_void, proxy_handle: usize) -> bool;
pub type FfiQueryRecycleFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    proxy_handle: usize,
    known_uses: u32,
    out_is_rt_proxy: *mut bool,
    out_ref_cnt_gt: *mut bool,
);
pub type FfiFindExistingFn = unsafe extern "C" fn(ctx: *mut c_void, by_scratch_key: bool, proxy_handle: usize) -> usize;
pub type FfiQueryBudgetFn = unsafe extern "C" fn(ctx: *mut c_void, proxy_handle: usize, out: *mut FfiBudgetProxyQuery);
pub type FfiQueryAssignStateFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    proxy_handle: usize,
    out_is_instantiated: *mut bool,
    out_is_lazy: *mut bool,
);
pub type FfiUnrefSurfaceFn = unsafe extern "C" fn(ctx: *mut c_void, surface_handle: usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_res_alloc_add_interval(
    owner_key: usize,
    proxy_id: u32,
    proxy_handle: usize,
    can_skip: bool,
    read_only: bool,
    start: u32,
    end: u32,
    actual_use: bool,
    allow_recycling: bool,
) -> u8 {
    let mut lease = AllocatorLease::take(owner_key);
    let outcome = lease.get_mut().add_interval(
        proxy_id,
        proxy_handle,
        can_skip,
        read_only,
        start,
        end,
        if actual_use { ActualUse::Yes } else { ActualUse::No },
        if allow_recycling {
            AllowRecycling::Yes
        } else {
            AllowRecycling::No
        },
    );
    match outcome {
        AddIntervalOutcome::Skipped => 0,
        AddIntervalOutcome::ReadOnly => 1,
        AddIntervalOutcome::Extended => 2,
        AddIntervalOutcome::Inserted => 3,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_res_alloc_record_failure(
    owner_key: usize,
    is_promise_proxy: bool,
) {
    let mut lease = AllocatorLease::take(owner_key);
    lease
        .get_mut()
        .record_failed_instantiation(is_promise_proxy);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_res_alloc_plan_assignment(
    owner_key: usize,
    reuse_scratch_textures: bool,
    ctx: *mut c_void,
    query_proxy: FfiQueryProxyFn,
    do_lazy: FfiDoLazyFn,
    query_recycle: FfiQueryRecycleFn,
    find_existing: FfiFindExistingFn,
) -> bool {
    let mut lease = AllocatorLease::take(owner_key);
    lease.get_mut().plan_assignment(
        reuse_scratch_textures,
        |proxy_handle| {
            let mut raw = FfiPlanProxyQuery {
                is_instantiated: false,
                is_lazy: false,
                is_fully_lazy: false,
                is_promise_proxy: false,
                is_render_target_proxy: false,
                unique_key_words: ptr::null(),
                unique_key_count: 0,
                scratch_key_words: ptr::null(),
                scratch_key_count: 0,
            };
            query_proxy(ctx, proxy_handle, &mut raw);
            PlanProxyQuery {
                is_instantiated: raw.is_instantiated,
                is_lazy: raw.is_lazy,
                is_fully_lazy: raw.is_fully_lazy,
                is_promise_proxy: raw.is_promise_proxy,
                is_render_target_proxy: raw.is_render_target_proxy,
                unique_key: key_from_raw(raw.unique_key_words, raw.unique_key_count),
                scratch_key: key_from_raw(raw.scratch_key_words, raw.scratch_key_count),
            }
        },
        |proxy_handle| do_lazy(ctx, proxy_handle),
        |proxy_handle, known_uses| {
            let mut is_rt = false;
            let mut ref_gt = false;
            query_recycle(ctx, proxy_handle, known_uses, &mut is_rt, &mut ref_gt);
            (is_rt, ref_gt)
        },
        |by_scratch, proxy_handle| find_existing(ctx, by_scratch, proxy_handle),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_res_alloc_compute_headroom(
    owner_key: usize,
    ctx: *mut c_void,
    query_budget: FfiQueryBudgetFn,
) -> usize {
    let mut lease = AllocatorLease::take(owner_key);
    lease.get_mut().compute_budget_headroom(|proxy_handle| {
        let mut raw = FfiBudgetProxyQuery {
            is_budgeted: false,
            is_instantiated: false,
            is_lazy: false,
            gpu_memory_size: 0,
        };
        query_budget(ctx, proxy_handle, &mut raw);
        BudgetProxyQuery {
            is_budgeted: raw.is_budgeted,
            is_instantiated: raw.is_instantiated,
            is_lazy: raw.is_lazy,
            gpu_memory_size: raw.gpu_memory_size,
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_res_alloc_pop_assign_step(
    owner_key: usize,
    ctx: *mut c_void,
    query_state: FfiQueryAssignStateFn,
    out_step: *mut FfiAssignStep,
) -> bool {
    if out_step.is_null() {
        return false;
    }
    let mut lease = AllocatorLease::take(owner_key);
    match lease.get_mut().pop_next_assign_step(|proxy_handle| {
        let mut inst = false;
        let mut lazy = false;
        query_state(ctx, proxy_handle, &mut inst, &mut lazy);
        (inst, lazy)
    }) {
        None => {
            *out_step = FfiAssignStep {
                kind: 0,
                proxy_handle: 0,
                originating_proxy_handle: 0,
                existing_surface_handle: 0,
            };
            false
        }
        Some(AssignStep::SkipInstantiated) => {
            *out_step = FfiAssignStep {
                kind: 1,
                proxy_handle: 0,
                originating_proxy_handle: 0,
                existing_surface_handle: 0,
            };
            true
        }
        Some(AssignStep::DoLazyInstantiation { proxy_handle }) => {
            *out_step = FfiAssignStep {
                kind: 2,
                proxy_handle,
                originating_proxy_handle: 0,
                existing_surface_handle: 0,
            };
            true
        }
        Some(AssignStep::InstantiateRegister {
            proxy_handle,
            originating_proxy_handle,
            existing_surface_handle,
            ..
        }) => {
            *out_step = FfiAssignStep {
                kind: 3,
                proxy_handle,
                originating_proxy_handle,
                existing_surface_handle,
            };
            true
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_res_alloc_reset(
    owner_key: usize,
    ctx: *mut c_void,
    unref_surface: Option<FfiUnrefSurfaceFn>,
) {
    let mut lease = AllocatorLease::take(owner_key);
    let handles = lease.get_mut().drain_existing_surface_handles();
    lease.get_mut().reset();
    drop(lease);
    if let Some(cb) = unref_surface {
        for h in handles {
            cb(ctx, h);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_res_alloc_destroy(
    owner_key: usize,
    ctx: *mut c_void,
    unref_surface: Option<FfiUnrefSurfaceFn>,
) {
    let removed = {
        let mut map = allocator_registry().lock().unwrap();
        map.remove(&owner_key)
    };
    if let Some(mut alloc) = removed {
        let handles = alloc.drain_existing_surface_handles();
        if let Some(cb) = unref_surface {
            for h in handles {
                cb(ctx, h);
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_res_alloc_is_recyclable(
    reuse_scratch_textures: bool,
    is_render_target_proxy: bool,
    scratch_key_valid: bool,
    unique_key_valid: bool,
    ref_cnt_gt: bool,
    allow_recycling: bool,
) -> bool {
    resource_allocator::is_register_recyclable(
        reuse_scratch_textures,
        is_render_target_proxy,
        scratch_key_valid,
        unique_key_valid,
        ref_cnt_gt,
        if allow_recycling {
            AllowRecycling::Yes
        } else {
            AllowRecycling::No
        },
    )
}

// ============================================================================
// 2. GrResourceCache (`src/gpu/ganesh/GrResourceCache.cpp`)
// ============================================================================

fn cache_registry() -> &'static Mutex<HashMap<usize, Box<ResourceCacheState>>> {
    static REG: OnceLock<Mutex<HashMap<usize, Box<ResourceCacheState>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiTimestampReassign {
    pub handle: usize,
    pub new_timestamp: u32,
    pub new_index: usize,
    pub is_purgeable: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiResourceCacheCounters {
    pub bytes: usize,
    pub budgeted_count: i32,
    pub budgeted_bytes: usize,
    pub purgeable_bytes: usize,
    pub max_bytes: usize,
    pub timestamp: u32,
    pub high_water_count: i32,
    pub high_water_bytes: usize,
    pub budgeted_high_water_count: i32,
    pub budgeted_high_water_bytes: usize,
}

fn read_counters(c: &ResourceCacheState) -> FfiResourceCacheCounters {
    FfiResourceCacheCounters {
        bytes: c.bytes(),
        budgeted_count: c.budgeted_count(),
        budgeted_bytes: c.budgeted_bytes(),
        purgeable_bytes: c.purgeable_bytes(),
        max_bytes: c.max_bytes(),
        timestamp: c.current_timestamp(),
        high_water_count: c.high_water_count(),
        high_water_bytes: c.high_water_bytes(),
        budgeted_high_water_count: c.budgeted_high_water_count(),
        budgeted_high_water_bytes: c.budgeted_high_water_bytes(),
    }
}

pub type FfiApplyTimestampsFn =
    unsafe extern "C" fn(ctx: *mut c_void, items: *const FfiTimestampReassign, count: usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_create(owner_key: usize) {
    let mut map = cache_registry().lock().unwrap();
    map.insert(owner_key, Box::new(ResourceCacheState::new()));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_destroy(owner_key: usize) {
    let mut map = cache_registry().lock().unwrap();
    map.remove(&owner_key);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_set_limit(
    owner_key: usize,
    bytes: usize,
    out_counters: *mut FfiResourceCacheCounters,
) {
    let mut map = cache_registry().lock().unwrap();
    if let Some(cache) = map.get_mut(&owner_key) {
        cache.set_limit(bytes);
        if !out_counters.is_null() {
            *out_counters = read_counters(cache);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_change_timestamp(owner_key: usize, new_ts: u32) {
    let mut map = cache_registry().lock().unwrap();
    if let Some(cache) = map.get_mut(&owner_key) {
        cache.change_timestamp(new_ts);
    }
}

unsafe fn emit_reassignments(
    reassignments: &[TimestampReassign],
    ctx: *mut c_void,
    cb: Option<FfiApplyTimestampsFn>,
) {
    if reassignments.is_empty() {
        return;
    }
    if let Some(f) = cb {
        let ffi_items: Vec<FfiTimestampReassign> = reassignments
            .iter()
            .map(|r| FfiTimestampReassign {
                handle: r.handle,
                new_timestamp: r.new_timestamp,
                new_index: r.new_index,
                is_purgeable: r.is_purgeable,
            })
            .collect();
        f(ctx, ffi_items.as_ptr(), ffi_items.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_insert_resource(
    owner_key: usize,
    handle: usize,
    gpu_memory_size: usize,
    budgeted_type: u8,
    refs_wrapped_objects: bool,
    scratch_words: *const u32,
    scratch_count: usize,
    ctx: *mut c_void,
    apply_ts_cb: Option<FfiApplyTimestampsFn>,
    out_counters: *mut FfiResourceCacheCounters,
) -> u32 {
    let sk = key_from_raw(scratch_words, scratch_count);
    let (ts, reassignments, counters) = {
        let mut map = cache_registry().lock().unwrap();
        let cache = map
            .entry(owner_key)
            .or_insert_with(|| Box::new(ResourceCacheState::new()));
        let (ts, re) = cache.insert_resource(
            handle,
            gpu_memory_size,
            BudgetedType::from_u8(budgeted_type),
            refs_wrapped_objects,
            sk,
        );
        (ts, re, read_counters(cache))
    };
    emit_reassignments(&reassignments, ctx, apply_ts_cb);
    if !out_counters.is_null() {
        *out_counters = counters;
    }
    ts
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_remove_resource(
    owner_key: usize,
    handle: usize,
    out_counters: *mut FfiResourceCacheCounters,
) {
    let mut map = cache_registry().lock().unwrap();
    if let Some(cache) = map.get_mut(&owner_key) {
        cache.remove_resource(handle);
        if !out_counters.is_null() {
            *out_counters = read_counters(cache);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_make_mru(
    owner_key: usize,
    handle: usize,
    ctx: *mut c_void,
    apply_ts_cb: Option<FfiApplyTimestampsFn>,
    out_counters: *mut FfiResourceCacheCounters,
) -> u32 {
    let (ts, reassignments, counters) = {
        let mut map = cache_registry().lock().unwrap();
        let cache = map
            .entry(owner_key)
            .or_insert_with(|| Box::new(ResourceCacheState::new()));
        let (ts, re) = cache.make_resource_mru(handle);
        (ts, re, read_counters(cache))
    };
    emit_reassignments(&reassignments, ctx, apply_ts_cb);
    if !out_counters.is_null() {
        *out_counters = counters;
    }
    ts
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_next_timestamp(
    owner_key: usize,
    ctx: *mut c_void,
    apply_ts_cb: Option<FfiApplyTimestampsFn>,
    out_new_cache_ts: *mut u32,
) -> u32 {
    let (ts, reassignments, cur_ts) = {
        let mut map = cache_registry().lock().unwrap();
        let cache = map
            .entry(owner_key)
            .or_insert_with(|| Box::new(ResourceCacheState::new()));
        let (ts, re) = cache.get_next_timestamp();
        (ts, re, cache.current_timestamp())
    };
    emit_reassignments(&reassignments, ctx, apply_ts_cb);
    if !out_new_cache_ts.is_null() {
        *out_new_cache_ts = cur_ts;
    }
    ts
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_mark_purgeable(
    owner_key: usize,
    handle: usize,
    now_ns: i64,
    ctx: *mut c_void,
    apply_ts_cb: Option<FfiApplyTimestampsFn>,
    out_ts: *mut u32,
    out_counters: *mut FfiResourceCacheCounters,
) -> u8 {
    let (ts, reassignments, action, counters) = {
        let mut map = cache_registry().lock().unwrap();
        let cache = map
            .entry(owner_key)
            .or_insert_with(|| Box::new(ResourceCacheState::new()));
        let (ts, re, act) = cache.mark_purgeable_and_evaluate(handle, now_ns);
        (ts, re, act, read_counters(cache))
    };
    emit_reassignments(&reassignments, ctx, apply_ts_cb);
    if !out_ts.is_null() {
        *out_ts = ts;
    }
    if !out_counters.is_null() {
        *out_counters = counters;
    }
    action as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_set_unique_key(
    owner_key: usize,
    handle: usize,
    words: *const u32,
    count: usize,
) {
    let uk = key_from_raw(words, count);
    let mut map = cache_registry().lock().unwrap();
    if let Some(cache) = map.get_mut(&owner_key) {
        cache.set_unique_key(handle, uk);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_remove_unique_key(owner_key: usize, handle: usize) {
    let mut map = cache_registry().lock().unwrap();
    if let Some(cache) = map.get_mut(&owner_key) {
        cache.remove_unique_key(handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_remove_scratch_key(owner_key: usize, handle: usize) {
    let mut map = cache_registry().lock().unwrap();
    if let Some(cache) = map.get_mut(&owner_key) {
        cache.remove_scratch_key(handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_did_change_budget_status(
    owner_key: usize,
    handle: usize,
    new_budgeted_type: u8,
    out_counters: *mut FfiResourceCacheCounters,
) {
    let mut map = cache_registry().lock().unwrap();
    if let Some(cache) = map.get_mut(&owner_key) {
        cache.did_change_budget_status(handle, BudgetedType::from_u8(new_budgeted_type));
        if !out_counters.is_null() {
            *out_counters = read_counters(cache);
        }
    }
}

pub type FfiHandleListCb = unsafe extern "C" fn(ctx: *mut c_void, handles: *const usize, count: usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_plan_headroom(
    owner_key: usize,
    desired_headroom_bytes: usize,
    ctx: *mut c_void,
    cb: Option<FfiHandleListCb>,
) -> bool {
    let plan = {
        let mut map = cache_registry().lock().unwrap();
        match map.get_mut(&owner_key) {
            Some(cache) => cache.plan_purge_to_make_headroom(desired_headroom_bytes),
            None => None,
        }
    };
    match plan {
        None => false,
        Some(handles) => {
            if let Some(f) = cb {
                f(ctx, handles.as_ptr(), handles.len());
            }
            true
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_plan_purge_scratch_unlocked(
    owner_key: usize,
    has_purge_time: bool,
    purge_time_ns: i64,
    ctx: *mut c_void,
    cb: Option<FfiHandleListCb>,
) {
    let handles = {
        let mut map = cache_registry().lock().unwrap();
        match map.get_mut(&owner_key) {
            Some(cache) => {
                let pt = if has_purge_time {
                    Some(purge_time_ns)
                } else {
                    None
                };
                cache.plan_purge_scratch_unlocked(pt)
            }
            None => Vec::new(),
        }
    };
    if let Some(f) = cb {
        f(ctx, handles.as_ptr(), handles.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_plan_purge_scratch_bytes(
    owner_key: usize,
    bytes_to_purge: usize,
    ctx: *mut c_void,
    cb: Option<FfiHandleListCb>,
) {
    let handles = {
        let mut map = cache_registry().lock().unwrap();
        match map.get_mut(&owner_key) {
            Some(cache) => cache.plan_purge_scratch_bytes(bytes_to_purge),
            None => Vec::new(),
        }
    };
    if let Some(f) = cb {
        f(ctx, handles.as_ptr(), handles.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_evaluate_zero_ref_policy(
    budgeted_type: u8,
    has_unique_key: bool,
    has_scratch_key: bool,
    refs_wrapped_objects: bool,
    over_budget: bool,
    would_fit: bool,
) -> u8 {
    let act: ZeroRefPurgeAction = resource_cache::evaluate_zero_ref_policy(
        BudgetedType::from_u8(budgeted_type),
        has_unique_key,
        has_scratch_key,
        refs_wrapped_objects,
        over_budget,
        would_fit,
    );
    act as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_compute_tmp_budget(
    current_bytes: usize,
    bytes_to_purge: usize,
) -> usize {
    resource_cache::compute_tmp_byte_budget(current_bytes, bytes_to_purge)
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiResourceCacheStats {
    pub total: i32,
    pub num_purgeable: i32,
    pub num_non_purgeable: i32,
    pub scratch: i32,
    pub wrapped: i32,
    pub unbudgeted_size: usize,
    pub bytes: usize,
    pub budgeted_count: i32,
    pub budgeted_bytes: usize,
    pub purgeable_bytes: usize,
    pub max_bytes: usize,
    pub high_water_count: i32,
    pub high_water_bytes: usize,
    pub budgeted_high_water_count: i32,
    pub budgeted_high_water_bytes: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cache_format_stats(
    stats: *const FfiResourceCacheStats,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if stats.is_null() {
        return 0;
    }
    let s = &*stats;
    let rs = ResourceCacheStats {
        total: s.total,
        num_purgeable: s.num_purgeable,
        num_non_purgeable: s.num_non_purgeable,
        scratch: s.scratch,
        wrapped: s.wrapped,
        unbudgeted_size: s.unbudgeted_size,
        bytes: s.bytes,
        budgeted_count: s.budgeted_count,
        budgeted_bytes: s.budgeted_bytes,
        purgeable_bytes: s.purgeable_bytes,
        max_bytes: s.max_bytes,
        high_water_count: s.high_water_count,
        high_water_bytes: s.high_water_bytes,
        budgeted_high_water_count: s.budgeted_high_water_count,
        budgeted_high_water_bytes: s.budgeted_high_water_bytes,
    };
    let text = resource_cache::format_cache_stats(&rs);
    write_str_to_c(&text, out_buf, out_cap)
}

// ============================================================================
// 3. GrThreadSafeCache & GrThreadSafePipelineBuilder
// ============================================================================

fn ts_cache_registry() -> &'static Mutex<HashMap<usize, Box<ThreadSafeCacheState>>> {
    static REG: OnceLock<Mutex<HashMap<usize, Box<ThreadSafeCacheState>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

struct TsCacheLease {
    key: usize,
    state: Option<Box<ThreadSafeCacheState>>,
}

impl TsCacheLease {
    fn take(key: usize) -> Self {
        let mut map = ts_cache_registry().lock().unwrap();
        let state = map
            .remove(&key)
            .unwrap_or_else(|| Box::new(ThreadSafeCacheState::new()));
        Self {
            key,
            state: Some(state),
        }
    }

    fn get_mut(&mut self) -> &mut ThreadSafeCacheState {
        self.state.as_mut().unwrap()
    }
}

impl Drop for TsCacheLease {
    fn drop(&mut self) {
        if let Some(state) = self.state.take() {
            let mut map = ts_cache_registry().lock().unwrap();
            map.insert(self.key, state);
        }
    }
}

pub type FfiBoolCb = unsafe extern "C" fn(ctx: *mut c_void) -> bool;
pub type FfiEntryPredCb = unsafe extern "C" fn(ctx: *mut c_void, entry_handle: usize) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_create(owner_key: usize) {
    let mut map = ts_cache_registry().lock().unwrap();
    map.insert(owner_key, Box::new(ThreadSafeCacheState::new()));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_destroy(owner_key: usize) {
    let mut map = ts_cache_registry().lock().unwrap();
    map.remove(&owner_key);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_num_entries(owner_key: usize) -> i32 {
    let map = ts_cache_registry().lock().unwrap();
    map.get(&owner_key).map_or(0, |s| s.num_entries() as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_approx_bytes(owner_key: usize) -> usize {
    let map = ts_cache_registry().lock().unwrap();
    map.get(&owner_key)
        .map_or(0, |s| s.approx_bytes_used_for_hash())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_has(
    owner_key: usize,
    words: *const u32,
    count: usize,
) -> bool {
    let key = key_from_raw(words, count);
    let map = ts_cache_registry().lock().unwrap();
    map.get(&owner_key).map_or(false, |s| s.has(&key))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_find_and_touch(
    owner_key: usize,
    words: *const u32,
    count: usize,
    now_ns: i64,
    out_kind: *mut u8,
) -> usize {
    let key = key_from_raw(words, count);
    let mut lease = TsCacheLease::take(owner_key);
    match lease.get_mut().find_and_touch(&key, now_ns) {
        Some((h, kind)) => {
            if !out_kind.is_null() {
                *out_kind = kind as u8;
            }
            h
        }
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_peek(
    owner_key: usize,
    words: *const u32,
    count: usize,
    out_kind: *mut u8,
) -> usize {
    let key = key_from_raw(words, count);
    let map = ts_cache_registry().lock().unwrap();
    match map.get(&owner_key).and_then(|s| s.peek(&key)) {
        Some((h, kind)) => {
            if !out_kind.is_null() {
                *out_kind = kind as u8;
            }
            h
        }
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_insert_mru(
    owner_key: usize,
    words: *const u32,
    count: usize,
    entry_handle: usize,
    kind: u8,
    now_ns: i64,
) -> bool {
    let key = key_from_raw(words, count);
    let k = match kind {
        1 => ThreadSafeEntryKind::View,
        2 => ThreadSafeEntryKind::VertexData,
        _ => ThreadSafeEntryKind::Empty,
    };
    let mut lease = TsCacheLease::take(owner_key);
    lease.get_mut().insert_mru(key, entry_handle, k, now_ns)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_remove(
    owner_key: usize,
    words: *const u32,
    count: usize,
) -> usize {
    let key = key_from_raw(words, count);
    let mut lease = TsCacheLease::take(owner_key);
    lease.get_mut().remove(&key).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_drop_all(
    owner_key: usize,
    ctx: *mut c_void,
    cb: Option<FfiHandleListCb>,
) {
    let handles = {
        let mut lease = TsCacheLease::take(owner_key);
        lease.get_mut().drop_all()
    };
    if let Some(f) = cb {
        f(ctx, handles.as_ptr(), handles.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_drop_unique_lru(
    owner_key: usize,
    ctx: *mut c_void,
    should_continue: FfiBoolCb,
    is_uniquely_held: FfiEntryPredCb,
    on_dropped: FfiEntryPredCb,
) {
    let mut lease = TsCacheLease::take(owner_key);
    let _ = lease.get_mut().drop_unique_refs_lru(
        || should_continue(ctx),
        |h| {
            if is_uniquely_held(ctx, h) {
                let _ = on_dropped(ctx, h);
                true
            } else {
                false
            }
        },
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ts_cache_drop_unique_older_than(
    owner_key: usize,
    purge_time_ns: i64,
    ctx: *mut c_void,
    is_uniquely_held: FfiEntryPredCb,
    on_dropped: FfiEntryPredCb,
) {
    let mut lease = TsCacheLease::take(owner_key);
    let _ = lease
        .get_mut()
        .drop_unique_refs_older_than(purge_time_ns, |h| {
            if is_uniquely_held(ctx, h) {
                let _ = on_dropped(ctx, h);
                true
            } else {
                false
            }
        });
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiPipelineBuilderStats {
    pub shader_compilations: i32,
    pub num_inline_compilation_failures: i32,
    pub inline_program_cache_stats: [i32; 3],
    pub num_pre_compilation_failures: i32,
    pub pre_program_cache_stats: [i32; 3],
    pub num_compilation_failures: i32,
    pub num_partial_compilation_successes: i32,
    pub num_compilation_successes: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pipeline_stats_dump(
    stats: *const FfiPipelineBuilderStats,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if stats.is_null() {
        return 0;
    }
    let s = &*stats;
    let snap = PipelineBuilderStatsSnapshot {
        shader_compilations: s.shader_compilations,
        num_inline_compilation_failures: s.num_inline_compilation_failures,
        inline_program_cache_stats: s.inline_program_cache_stats,
        num_pre_compilation_failures: s.num_pre_compilation_failures,
        pre_program_cache_stats: s.pre_program_cache_stats,
        num_compilation_failures: s.num_compilation_failures,
        num_partial_compilation_successes: s.num_partial_compilation_successes,
        num_compilation_successes: s.num_compilation_successes,
    };
    let text = thread_safe_cache::format_pipeline_builder_stats(&snap);
    write_str_to_c(&text, out_buf, out_cap)
}

// ============================================================================
// 4. Buffer Pools (`GrBufferAllocPool`, `GrRingBuffer`, `GrStagingBufferManager`,
//    `GrVertexChunkArray`, `GrEagerVertexAllocator`, `GrMeshBuffers`,
//    `GrClientMappedBufferManager`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiMakeSpacePlan {
    /// 0 = invalid/overflow, 1 = fits_in_current, 2 = need_new_block
    pub kind: u8,
    pub used_bytes: usize,
    pub pad: usize,
    pub offset: usize,
    pub aligned_size: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_plan_make_space(
    size: usize,
    alignment: usize,
    has_active_ptr: bool,
    block_size: usize,
    block_bytes_free: usize,
    out: *mut FfiMakeSpacePlan,
) {
    if out.is_null() {
        return;
    }
    match buffer_pools::plan_make_space(
        size,
        alignment,
        has_active_ptr,
        block_size,
        block_bytes_free,
    ) {
        MakeSpaceInBlock::InvalidOrOverflow => {
            *out = FfiMakeSpacePlan {
                kind: 0,
                used_bytes: 0,
                pad: 0,
                offset: 0,
                aligned_size: 0,
            };
        }
        MakeSpaceInBlock::FitsInCurrent {
            used_bytes,
            pad,
            offset,
            aligned_size,
        } => {
            *out = FfiMakeSpacePlan {
                kind: 1,
                used_bytes,
                pad,
                offset,
                aligned_size,
            };
        }
        MakeSpaceInBlock::NeedNewBlock => {
            *out = FfiMakeSpacePlan {
                kind: 2,
                used_bytes: 0,
                pad: 0,
                offset: 0,
                aligned_size: 0,
            };
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiMakeSpaceAtLeastPlan {
    /// 0 = invalid/overflow, 1 = use_current_block, 2 = create_new_block
    pub kind: u8,
    pub used_bytes: usize,
    pub pad: usize,
    pub request_size: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_plan_make_space_at_least(
    min_size: usize,
    fallback_size: usize,
    alignment: usize,
    has_active_block: bool,
    block_size: usize,
    block_bytes_free: usize,
    out: *mut FfiMakeSpaceAtLeastPlan,
) {
    if out.is_null() {
        return;
    }
    match buffer_pools::plan_make_space_at_least(
        min_size,
        fallback_size,
        alignment,
        has_active_block,
        block_size,
        block_bytes_free,
    ) {
        MakeSpaceAtLeastPlan::InvalidOrOverflow => {
            *out = FfiMakeSpaceAtLeastPlan {
                kind: 0,
                used_bytes: 0,
                pad: 0,
                request_size: 0,
            };
        }
        MakeSpaceAtLeastPlan::UseCurrentBlock { used_bytes, pad } => {
            *out = FfiMakeSpaceAtLeastPlan {
                kind: 1,
                used_bytes,
                pad,
                request_size: 0,
            };
        }
        MakeSpaceAtLeastPlan::CreateNewBlock { request_size } => {
            *out = FfiMakeSpaceAtLeastPlan {
                kind: 2,
                used_bytes: 0,
                pad: 0,
                request_size,
            };
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_align_down(x: usize, alignment: usize) -> usize {
    buffer_pools::align_down(x, alignment)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_create_block_size(
    request_size: usize,
    out_size: *mut usize,
) -> bool {
    match buffer_pools::compute_create_block_size(request_size) {
        Some(sz) => {
            if !out_size.is_null() {
                *out_size = sz;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_valid_block_size(
    actual_size: usize,
    requested_size: usize,
) -> bool {
    buffer_pools::is_valid_allocated_block_size(actual_size, requested_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_put_back(
    bytes: usize,
    block_size: usize,
    block_bytes_free: usize,
    bytes_in_use: usize,
    out_new_free: *mut usize,
    out_new_in_use: *mut usize,
) -> bool {
    let (nf, niu, destroy) =
        buffer_pools::plan_put_back(bytes, block_size, block_bytes_free, bytes_in_use);
    if !out_new_free.is_null() {
        *out_new_free = nf;
    }
    if !out_new_in_use.is_null() {
        *out_new_in_use = niu;
    }
    destroy
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_should_map(
    map_flags: u32,
    size: usize,
    map_threshold: usize,
) -> bool {
    buffer_pools::should_map_gpu_buffer(map_flags, size, map_threshold)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_should_use_cpu(
    prefer_client_side_dynamic: bool,
    is_draw_indirect: bool,
    use_client_side_indirect: bool,
) -> bool {
    buffer_pools::should_use_cpu_buffer(
        prefer_client_side_dynamic,
        is_draw_indirect,
        use_client_side_indirect,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_vertex_bytes(
    vertex_size: usize,
    vertex_count: i32,
    out_bytes: *mut usize,
) -> bool {
    match buffer_pools::vertex_make_space_bytes(vertex_size, vertex_count) {
        Some(b) => {
            if !out_bytes.is_null() {
                *out_bytes = b;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_vertex_at_least_bytes(
    vertex_size: usize,
    min_count: i32,
    fallback_count: i32,
    out_min: *mut usize,
    out_fallback: *mut usize,
) -> bool {
    match buffer_pools::vertex_make_space_at_least_bytes(vertex_size, min_count, fallback_count) {
        Some((m, f)) => {
            if !out_min.is_null() {
                *out_min = m;
            }
            if !out_fallback.is_null() {
                *out_fallback = f;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_index_bytes(
    index_count: i32,
    out_bytes: *mut usize,
) -> bool {
    match buffer_pools::index_make_space_bytes(index_count) {
        Some(b) => {
            if !out_bytes.is_null() {
                *out_bytes = b;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_index_at_least_bytes(
    min_count: i32,
    fallback_count: i32,
    out_min: *mut usize,
    out_fallback: *mut usize,
) -> bool {
    match buffer_pools::index_make_space_at_least_bytes(min_count, fallback_count) {
        Some((m, f)) => {
            if !out_min.is_null() {
                *out_min = m;
            }
            if !out_fallback.is_null() {
                *out_fallback = f;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_pool_draw_indirect_bytes(
    draw_count: i32,
    indexed: bool,
    out_bytes: *mut usize,
) -> bool {
    let res = if indexed {
        buffer_pools::draw_indexed_indirect_bytes(draw_count)
    } else {
        buffer_pools::draw_indirect_bytes(draw_count)
    };
    match res {
        Some(b) => {
            if !out_bytes.is_null() {
                *out_bytes = b;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cpu_cache_select_slot(
    size: usize,
    has_buffer: *const bool,
    is_unique: *const bool,
    max_slots: usize,
    out_slot: *mut usize,
) -> u8 {
    let mut states = Vec::with_capacity(max_slots);
    if !has_buffer.is_null() && !is_unique.is_null() && max_slots > 0 {
        let hb = slice::from_raw_parts(has_buffer, max_slots);
        let iu = slice::from_raw_parts(is_unique, max_slots);
        for i in 0..max_slots {
            states.push((hb[i], iu[i]));
        }
    }
    match buffer_pools::select_cpu_cache_slot(size, &states) {
        CpuCacheSlotAction::ReturnNull => 0,
        CpuCacheSlotAction::ReuseSlot(s) => {
            if !out_slot.is_null() {
                *out_slot = s;
            }
            1
        }
        CpuCacheSlotAction::FillNewSlot(s) => {
            if !out_slot.is_null() {
                *out_slot = s;
            }
            2
        }
        CpuCacheSlotAction::AllocTemp => 3,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ring_get_offset(
    total_size: usize,
    alignment: usize,
    head: *mut usize,
    tail: usize,
    size: usize,
) -> usize {
    if head.is_null() {
        return total_size;
    }
    match buffer_pools::ring_get_allocation_offset(total_size, alignment, *head, tail, size) {
        Some((offset, new_head)) => {
            *head = new_head;
            offset
        }
        None => total_size,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ring_suballocate(
    total_size: *mut usize,
    alignment: usize,
    head: *mut usize,
    tail: *mut usize,
    gen_id: *mut u64,
    has_current_buffer: bool,
    size: usize,
    out_offset: *mut usize,
) -> bool {
    if total_size.is_null() || head.is_null() || tail.is_null() || gen_id.is_null() {
        return false;
    }
    let mut state = RingBufferState {
        total_size: *total_size,
        alignment,
        head: *head,
        tail: *tail,
        gen_id: *gen_id,
        new_allocation: false,
    };
    let action = state.suballocate(size, has_current_buffer);
    *total_size = state.total_size;
    *head = state.head;
    *tail = state.tail;
    *gen_id = state.gen_id;
    match action {
        RingSuballocateAction::ReuseCurrent { offset } => {
            if !out_offset.is_null() {
                *out_offset = offset;
            }
            false // false = reused current buffer
        }
        RingSuballocateAction::CreateNewBuffer { offset, .. } => {
            if !out_offset.is_null() {
                *out_offset = offset;
            }
            true // true = must create new GPU buffer of *total_size
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_staging_plan_slice(
    total_sizes: *const usize,
    current_offsets: *const usize,
    num_buffers: usize,
    size: usize,
    required_alignment: usize,
    min_staging_buffer_size: usize,
    out_buffer_index: *mut usize,
    out_offset: *mut usize,
    out_next_offset: *mut usize,
    out_new_buffer_size: *mut usize,
) -> bool {
    let mut bufs = Vec::with_capacity(num_buffers);
    if !total_sizes.is_null() && !current_offsets.is_null() && num_buffers > 0 {
        let ts = slice::from_raw_parts(total_sizes, num_buffers);
        let co = slice::from_raw_parts(current_offsets, num_buffers);
        for i in 0..num_buffers {
            bufs.push((ts[i], co[i]));
        }
    }
    match buffer_pools::plan_staging_buffer_slice(
        &bufs,
        size,
        required_alignment,
        min_staging_buffer_size,
    ) {
        StagingSlicePlan::UseExisting {
            buffer_index,
            offset,
            next_offset,
        } => {
            if !out_buffer_index.is_null() {
                *out_buffer_index = buffer_index;
            }
            if !out_offset.is_null() {
                *out_offset = offset;
            }
            if !out_next_offset.is_null() {
                *out_next_offset = next_offset;
            }
            true // found existing
        }
        StagingSlicePlan::AllocateNew {
            new_buffer_size,
            next_offset,
        } => {
            if !out_new_buffer_size.is_null() {
                *out_new_buffer_size = new_buffer_size;
            }
            if !out_next_offset.is_null() {
                *out_next_offset = next_offset;
            }
            if !out_offset.is_null() {
                *out_offset = 0;
            }
            false // allocate new
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vertex_chunk_prepare(
    is_first_chunk: bool,
    stride: usize,
    min_count: i32,
    current_min_per_chunk: i32,
    out_clamped_min: *mut i32,
    out_min_alloc: *mut i32,
) {
    let (c, a) = buffer_pools::vertex_chunk_prepare_alloc(
        is_first_chunk,
        stride,
        min_count,
        current_min_per_chunk,
    );
    if !out_clamped_min.is_null() {
        *out_clamped_min = c;
    }
    if !out_min_alloc.is_null() {
        *out_min_alloc = a;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vertex_chunk_fallback(stride: usize, min_count: i32) -> i32 {
    buffer_pools::vertex_chunk_fallback_min(stride, min_count)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vertex_chunk_grow(
    stride: usize,
    current_min_per_chunk: i32,
) -> i32 {
    buffer_pools::vertex_chunk_grow_min(stride, current_min_per_chunk)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_eager_put_back_count(
    lock_count: i32,
    actual_count: i32,
) -> i32 {
    buffer_pools::eager_dynamic_put_back_count(lock_count, actual_count)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_eager_cpu_realloc_bytes(
    actual_count: i32,
    stride: usize,
) -> usize {
    buffer_pools::eager_cpu_realloc_bytes(actual_count, stride)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mesh_buffer_update_path(
    context_valid_and_matches: bool,
    transfer_b2b_supported: bool,
) -> u8 {
    buffer_pools::select_mesh_buffer_update_path(context_valid_and_matches, transfer_b2b_supported)
        as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_should_post_buffer_finished(
    intended_recipient: u32,
    potential_recipient: u32,
) -> bool {
    buffer_pools::should_post_buffer_finished_message(intended_recipient, potential_recipient)
}

// ============================================================================
// 5. Base GPU Resources, Gpu, Surface, Texture, Attachment, ResourceProvider
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_create_resource_unique_id() -> u32 {
    gpu_resources::create_gpu_resource_unique_id()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_next_managed_trace_key() -> u32 {
    gpu_resources::next_managed_resource_trace_key()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_resource_is_purgeable(
    has_ref: bool,
    has_no_cmd_buf_usages: bool,
    budgeted_type: u8,
    has_unique_key: bool,
) -> bool {
    gpu_resources::gpu_resource_is_purgeable(
        has_ref,
        has_no_cmd_buf_usages,
        BudgetedType::from_u8(budgeted_type),
        has_unique_key,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_resource_can_set_unique_key(
    budgeted_type: u8,
    refs_wrapped: bool,
    was_destroyed: bool,
) -> bool {
    gpu_resources::gpu_resource_can_set_unique_key(
        BudgetedType::from_u8(budgeted_type),
        refs_wrapped,
        was_destroyed,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_resource_can_make_budgeted(
    was_destroyed: bool,
    budgeted_type: u8,
) -> bool {
    gpu_resources::gpu_resource_can_make_budgeted(
        was_destroyed,
        BudgetedType::from_u8(budgeted_type),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_resource_can_make_unbudgeted(
    was_destroyed: bool,
    budgeted_type: u8,
    has_unique_key: bool,
) -> bool {
    gpu_resources::gpu_resource_can_make_unbudgeted(
        was_destroyed,
        BudgetedType::from_u8(budgeted_type),
        has_unique_key,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_resource_name(
    unique_id: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let s = gpu_resources::format_gpu_resource_name(unique_id);
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_attachment_gpu_memory_size(
    supported_usages: u8,
    is_memoryless: bool,
    compression_type: i32,
    width: i32,
    height: i32,
    bytes_per_block: usize,
    sample_cnt: i32,
) -> usize {
    let comp = TextureCompressionType::from_i32(compression_type)
        .unwrap_or(TextureCompressionType::None);
    gpu_resources::attachment_gpu_memory_size(
        supported_usages,
        is_memoryless,
        comp,
        ISize { width, height },
        bytes_per_block,
        sample_cnt,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_attachment_build_key_words(
    width: i32,
    height: i32,
    format_key: u64,
    required_usage: u8,
    sample_cnt: i32,
    is_protected: bool,
    is_memoryless: bool,
    out_words: *mut u32,
) {
    if out_words.is_null() {
        return;
    }
    let w = gpu_resources::build_attachment_key_words(
        ISize { width, height },
        format_key,
        required_usage,
        sample_cnt,
        is_protected,
        is_memoryless,
    );
    ptr::copy_nonoverlapping(w.as_ptr(), out_words, 5);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_attachment_should_compute_scratch_key(
    supported_usages: u8,
) -> bool {
    gpu_resources::attachment_should_compute_scratch_key(supported_usages)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_compute_size(
    is_external: bool,
    compression_type: i32,
    bytes_per_pixel: usize,
    width: i32,
    height: i32,
    color_samples_per_pixel: i32,
    mipmapped: bool,
    bin_size: bool,
) -> usize {
    let comp = TextureCompressionType::from_i32(compression_type)
        .unwrap_or(TextureCompressionType::None);
    gpu_resources::compute_surface_size(
        is_external,
        comp,
        bytes_per_pixel,
        ISize { width, height },
        color_samples_per_pixel,
        mipmapped,
        bin_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_texture_max_mipmap_level(
    mipmap_status: u8,
    width: i32,
    height: i32,
) -> i32 {
    gpu_resources::texture_max_mipmap_level(MipmapStatus::from_u8(mipmap_status), width, height)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_texture_mark_mipmaps_dirty(status: u8) -> u8 {
    MipmapStatus::from_u8(status).mark_dirty() as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_texture_build_scratch_key_words(
    width: i32,
    height: i32,
    format_key: u64,
    renderable: bool,
    sample_cnt: i32,
    mipmapped: bool,
    is_protected: bool,
    out_words: *mut u32,
) {
    if out_words.is_null() {
        return;
    }
    let w = gpu_resources::build_texture_scratch_key_words(
        ISize { width, height },
        format_key,
        renderable,
        sample_cnt,
        mipmapped,
        is_protected,
    );
    ptr::copy_nonoverlapping(w.as_ptr(), out_words, 5);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_buffer_scratch_key_words(
    size: usize,
    intended_type: u32,
    out_words: *mut u32,
) -> usize {
    let (count, words) =
        gpu_resources::build_dynamic_buffer_scratch_key_words(size, intended_type);
    if !out_words.is_null() {
        ptr::copy_nonoverlapping(words.as_ptr(), out_words, count);
    }
    count
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_buffer_can_clear_to_zero(
    was_destroyed: bool,
    is_xfer_gpu_to_cpu: bool,
) -> bool {
    gpu_resources::gpu_buffer_can_clear_to_zero(was_destroyed, is_xfer_gpu_to_cpu)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_buffer_can_update_data(
    was_destroyed: bool,
    is_xfer_gpu_to_cpu: bool,
    preserve: bool,
    offset: usize,
    size: usize,
    preserve_alignment: usize,
) -> bool {
    gpu_resources::gpu_buffer_can_update_data(
        was_destroyed,
        is_xfer_gpu_to_cpu,
        preserve,
        offset,
        size,
        preserve_alignment,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rt_should_attach_stencil(
    has_new: bool,
    has_existing: bool,
) -> bool {
    gpu_resources::render_target_should_attach_stencil(has_new, has_existing)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_validate_texel_levels(
    width: i32,
    height: i32,
    bpp: usize,
    has_pixels: *const bool,
    row_bytes: *const usize,
    level_count: usize,
    write_pixels_row_bytes_support: bool,
) -> bool {
    if has_pixels.is_null() || row_bytes.is_null() || level_count == 0 {
        return false;
    }
    let hp = slice::from_raw_parts(has_pixels, level_count);
    let rb = slice::from_raw_parts(row_bytes, level_count);
    let mut levels = Vec::with_capacity(level_count);
    for i in 0..level_count {
        levels.push((hp[i], rb[i]));
    }
    gpu_resources::validate_texel_levels(
        ISize { width, height },
        bpp,
        &levels,
        write_pixels_row_bytes_support,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_mip_level_count(
    width: i32,
    height: i32,
    mipmapped: bool,
) -> i32 {
    gpu_resources::compute_mip_level_count_from_dims(ISize { width, height }, mipmapped)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_level_clear_mask(
    should_init: bool,
    texel_level_count: i32,
    base_has_pixels: bool,
) -> u32 {
    gpu_resources::compute_texel_level_clear_mask(should_init, texel_level_count, base_has_pixels)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_can_create_buffer(
    is_xfer_buffer: bool,
    is_static: bool,
) -> bool {
    gpu_resources::gpu_can_create_buffer(is_xfer_buffer, is_static)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_validate_read_pixels(
    surf_w: i32,
    surf_h: i32,
    rect_l: i32,
    rect_t: i32,
    rect_r: i32,
    rect_b: i32,
    dst_bpp: usize,
    row_bytes: usize,
    read_pixels_row_bytes_support: bool,
) -> bool {
    gpu_resources::gpu_validate_read_pixels(
        ISize { width: surf_w, height: surf_h },
        IRect::make_ltrb(rect_l, rect_t, rect_r, rect_b),
        dst_bpp,
        row_bytes,
        read_pixels_row_bytes_support,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_validate_write_pixels_rect(
    read_only: bool,
    surf_w: i32,
    surf_h: i32,
    rect_l: i32,
    rect_t: i32,
    rect_r: i32,
    rect_b: i32,
    mip_level_count: i32,
) -> bool {
    gpu_resources::gpu_validate_write_pixels_rect(
        read_only,
        ISize { width: surf_w, height: surf_h },
        IRect::make_ltrb(rect_l, rect_t, rect_r, rect_b),
        mip_level_count,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_validate_transfer_pixels_to(
    read_only: bool,
    tex_w: i32,
    tex_h: i32,
    rect_l: i32,
    rect_t: i32,
    rect_r: i32,
    rect_b: i32,
    buffer_bpp: usize,
    row_bytes: usize,
    write_pixels_row_bytes_support: bool,
) -> bool {
    gpu_resources::gpu_validate_transfer_pixels_to(
        read_only,
        ISize { width: tex_w, height: tex_h },
        IRect::make_ltrb(rect_l, rect_t, rect_r, rect_b),
        buffer_bpp,
        row_bytes,
        write_pixels_row_bytes_support,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_validate_transfer_pixels_from(
    surf_w: i32,
    surf_h: i32,
    rect_l: i32,
    rect_t: i32,
    rect_r: i32,
    rect_b: i32,
) -> bool {
    gpu_resources::gpu_validate_transfer_pixels_from(
        ISize { width: surf_w, height: surf_h },
        IRect::make_ltrb(rect_l, rect_t, rect_r, rect_b),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_compressed_data_is_correct(
    width: i32,
    height: i32,
    compression_type: i32,
    mipmapped: bool,
    length: usize,
) -> bool {
    let comp = TextureCompressionType::from_i32(compression_type)
        .unwrap_or(TextureCompressionType::None);
    gpu_resources::compressed_data_is_correct(ISize { width, height }, comp, mipmapped, length)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_validate_create_compressed_texture(
    width: i32,
    height: i32,
    max_texture_size: i32,
    has_data: bool,
    compression_type: i32,
    is_texturable_2d: bool,
    mipmapped: bool,
    data_size: usize,
) -> bool {
    let comp = TextureCompressionType::from_i32(compression_type)
        .unwrap_or(TextureCompressionType::None);
    gpu_resources::gpu_validate_create_compressed_texture(
        ISize { width, height },
        max_texture_size,
        has_data,
        comp,
        is_texturable_2d,
        mipmapped,
        data_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_validate_create_backend_texture(
    format_valid: bool,
    is_compressed: bool,
    width: i32,
    height: i32,
    max_texture_size: i32,
    mipmapped: bool,
    mipmap_support: bool,
) -> bool {
    gpu_resources::gpu_validate_create_backend_texture(
        format_valid,
        is_compressed,
        ISize { width, height },
        max_texture_size,
        mipmapped,
        mipmap_support,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_validate_create_compressed_backend_texture(
    format_valid: bool,
    compression_type: i32,
    width: i32,
    height: i32,
    max_texture_size: i32,
    mipmapped: bool,
    mipmap_support: bool,
) -> bool {
    let comp = TextureCompressionType::from_i32(compression_type)
        .unwrap_or(TextureCompressionType::None);
    gpu_resources::gpu_validate_create_compressed_backend_texture(
        format_valid,
        comp,
        ISize { width, height },
        max_texture_size,
        mipmapped,
        mipmap_support,
    )
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiGpuStats {
    pub texture_creates: i32,
    pub texture_uploads: i32,
    pub transfers_to_texture: i32,
    pub transfers_from_surface: i32,
    pub stencil_attachment_creates: i32,
    pub msaa_attachment_creates: i32,
    pub num_draws: i32,
    pub num_scratch_textures_reused: i32,
    pub num_scratch_msaa_attachments_reused: i32,
    pub render_passes: i32,
    pub num_reordered_dags_over_budget: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gpu_stats_dump(
    stats: *const FfiGpuStats,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if stats.is_null() {
        return 0;
    }
    let s = &*stats;
    let snap = GpuStatsSnapshot {
        texture_creates: s.texture_creates,
        texture_uploads: s.texture_uploads,
        transfers_to_texture: s.transfers_to_texture,
        transfers_from_surface: s.transfers_from_surface,
        stencil_attachment_creates: s.stencil_attachment_creates,
        msaa_attachment_creates: s.msaa_attachment_creates,
        num_draws: s.num_draws,
        num_scratch_textures_reused: s.num_scratch_textures_reused,
        num_scratch_msaa_attachments_reused: s.num_scratch_msaa_attachments_reused,
        render_passes: s.render_passes,
        num_reordered_dags_over_budget: s.num_reordered_dags_over_budget,
    };
    let text = gpu_resources::format_gpu_stats(&snap);
    write_str_to_c(&text, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rp_dynamic_buffer_size(
    size: usize,
    is_uniform: bool,
) -> usize {
    gpu_resources::compute_dynamic_buffer_alloc_size(size, is_uniform)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rp_fill_patterned_indices(
    pattern: *const u16,
    pattern_size: usize,
    reps: usize,
    vert_count: usize,
    out_indices: *mut u16,
) {
    if pattern.is_null() || out_indices.is_null() || pattern_size == 0 || reps == 0 {
        return;
    }
    let pat = slice::from_raw_parts(pattern, pattern_size);
    let out = slice::from_raw_parts_mut(out_indices, pattern_size * reps);
    gpu_resources::fill_patterned_indices(pat, reps, vert_count, out);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rp_quad_constants(
    aa: bool,
    out_max_quads: *mut i32,
    out_verts_per_quad: *mut i32,
    out_indices_per_quad: *mut i32,
) -> *const u16 {
    if aa {
        if !out_max_quads.is_null() {
            *out_max_quads = gpu_resources::MAX_NUM_AA_QUADS;
        }
        if !out_verts_per_quad.is_null() {
            *out_verts_per_quad = gpu_resources::VERTS_PER_AA_QUAD;
        }
        if !out_indices_per_quad.is_null() {
            *out_indices_per_quad = gpu_resources::INDICES_PER_AA_QUAD;
        }
        gpu_resources::AA_QUAD_INDEX_PATTERN.as_ptr()
    } else {
        if !out_max_quads.is_null() {
            *out_max_quads = gpu_resources::MAX_NUM_NON_AA_QUADS;
        }
        if !out_verts_per_quad.is_null() {
            *out_verts_per_quad = gpu_resources::VERTS_PER_NON_AA_QUAD;
        }
        if !out_indices_per_quad.is_null() {
            *out_indices_per_quad = gpu_resources::INDICES_PER_NON_AA_QUAD;
        }
        gpu_resources::NON_AA_QUAD_INDEX_PATTERN.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rp_plan_prepare_level(
    has_pixels: bool,
    width: i32,
    height: i32,
    row_bytes_support: bool,
    orig_ct: i32,
    orig_bpp: usize,
    allowed_ct: i32,
    allowed_bpp: usize,
    in_row_bytes: usize,
    out_actual_rb: *mut usize,
    out_temp_rb: *mut usize,
    out_temp_bytes: *mut usize,
) -> u8 {
    match gpu_resources::plan_prepare_level(
        has_pixels,
        ISize { width, height },
        row_bytes_support,
        orig_ct,
        orig_bpp,
        allowed_ct,
        allowed_bpp,
        in_row_bytes,
    ) {
        PrepareLevelPlan::Empty => 0,
        PrepareLevelPlan::InvalidRowBytes => 1,
        PrepareLevelPlan::UseInPlace { actual_row_bytes } => {
            if !out_actual_rb.is_null() {
                *out_actual_rb = actual_row_bytes;
            }
            2
        }
        PrepareLevelPlan::ConvertToTemp {
            actual_row_bytes,
            temp_row_bytes,
            temp_bytes,
        } => {
            if !out_actual_rb.is_null() {
                *out_actual_rb = actual_row_bytes;
            }
            if !out_temp_rb.is_null() {
                *out_temp_rb = temp_row_bytes;
            }
            if !out_temp_bytes.is_null() {
                *out_temp_bytes = temp_bytes;
            }
            3
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rp_num_stencil_samples(
    rt_samples: i32,
    use_msaa_surface: bool,
    internal_msaa_count: i32,
) -> i32 {
    gpu_resources::num_stencil_samples(rt_samples, use_msaa_surface, internal_msaa_count)
}

// ============================================================================
// 6. Proxies, Views, YUVA Proxies, and ProxyProvider
// ============================================================================

fn backing_fit_from_i32(v: i32) -> BackingFit {
    if v == 1 {
        BackingFit::Exact
    } else {
        BackingFit::Approx
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_backing_store_dims(
    width: i32,
    height: i32,
    fit: i32,
    has_target: bool,
    target_w: i32,
    target_h: i32,
    out_w: *mut i32,
    out_h: *mut i32,
) {
    let target = if has_target {
        Some(ISize {
            width: target_w,
            height: target_h,
        })
    } else {
        None
    };
    let d = proxies::proxy_backing_store_dimensions(
        ISize { width, height },
        backing_fit_from_i32(fit),
        target,
    );
    if !out_w.is_null() {
        *out_w = d.width;
    }
    if !out_h.is_null() {
        *out_h = d.height;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_is_functionally_exact(
    width: i32,
    height: i32,
    fit: i32,
) -> bool {
    proxies::proxy_is_functionally_exact(ISize { width, height }, backing_fit_from_i32(fit))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_can_skip_allocator(
    use_allocator: bool,
    is_instantiated: bool,
    target_has_scratch_key: bool,
) -> bool {
    proxies::proxy_can_skip_resource_allocator(
        use_allocator,
        is_instantiated,
        target_has_scratch_key,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_copy_geometry(
    src_w: i32,
    src_h: i32,
    rect_l: i32,
    rect_t: i32,
    rect_r: i32,
    rect_b: i32,
    rects_must_match: bool,
    out_dst_w: *mut i32,
    out_dst_h: *mut i32,
    out_dst_x: *mut i32,
    out_dst_y: *mut i32,
    out_clip_l: *mut i32,
    out_clip_t: *mut i32,
    out_clip_r: *mut i32,
    out_clip_b: *mut i32,
) -> bool {
    match proxies::compute_proxy_copy_geometry(
        ISize {
            width: src_w,
            height: src_h,
        },
        IRect::make_ltrb(rect_l, rect_t, rect_r, rect_b),
        rects_must_match,
    ) {
        Some(g) => {
            if !out_dst_w.is_null() {
                *out_dst_w = g.dst_width;
            }
            if !out_dst_h.is_null() {
                *out_dst_h = g.dst_height;
            }
            if !out_dst_x.is_null() {
                *out_dst_x = g.dst_point.x;
            }
            if !out_dst_y.is_null() {
                *out_dst_y = g.dst_point.y;
            }
            if !out_clip_l.is_null() {
                *out_clip_l = g.clipped_src_rect.left;
            }
            if !out_clip_t.is_null() {
                *out_clip_t = g.clipped_src_rect.top;
            }
            if !out_clip_r.is_null() {
                *out_clip_r = g.clipped_src_rect.right;
            }
            if !out_clip_b.is_null() {
                *out_clip_b = g.clipped_src_rect.bottom;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_dump(
    proxy_id: u32,
    has_surface: bool,
    surface_id: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let s = proxies::format_surface_proxy_dump(
        proxy_id,
        if has_surface { Some(surface_id) } else { None },
    );
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_callback_desc_dims(
    is_fully_lazy: bool,
    is_functionally_exact: bool,
    width: i32,
    height: i32,
    out_w: *mut i32,
    out_h: *mut i32,
    out_fit: *mut i32,
) {
    let (d, fit) = proxies::proxy_callback_desc_dims_and_fit(
        is_fully_lazy,
        is_functionally_exact,
        ISize { width, height },
    );
    if !out_w.is_null() {
        *out_w = d.width;
    }
    if !out_h.is_null() {
        *out_h = d.height;
    }
    if !out_fit.is_null() {
        *out_fit = fit as i32;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rt_proxy_max_window_rects(
    gl_rt_fboid_is_0: bool,
    caps_max: i32,
) -> i32 {
    proxies::rt_proxy_max_window_rectangles(gl_rt_fboid_is_0, caps_max)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rt_proxy_can_use_stencil(
    avoid_stencil: bool,
    wraps_vk_scb: bool,
    is_instantiated: bool,
    is_lazy: bool,
    is_opengl: bool,
    is_texture_proxy: bool,
    target_can_stencil: bool,
) -> bool {
    proxies::rt_proxy_can_use_stencil(
        avoid_stencil,
        wraps_vk_scb,
        is_instantiated,
        is_lazy,
        is_opengl,
        is_texture_proxy,
        target_can_stencil,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_rt_proxy_uninstantiated_samples(num_samples: i32) -> i32 {
    proxies::rt_proxy_uninstantiated_color_samples(num_samples)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_trt_proxy_needs_manual_resolve(
    num_samples: i32,
    msaa_resolves_automatically: bool,
) -> bool {
    proxies::trt_proxy_requires_manual_msaa_resolve(num_samples, msaa_resolves_automatically)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_views_equal(
    id1: u32,
    origin1: i32,
    swizzle1: u16,
    id2: u32,
    origin2: i32,
    swizzle2: u16,
) -> bool {
    proxies::proxy_views_equal(id1, origin1, swizzle1, id2, origin2, swizzle2)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_view_concat_swizzle(a: u16, b: u16) -> u16 {
    proxies::proxy_view_concat_swizzle(a, b)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_yuva_validate_proxies(
    num_planes: usize,
    present: *const bool,
    mipmapped: *const bool,
    out_all_mipmapped: *mut bool,
) -> bool {
    if present.is_null() || mipmapped.is_null() || num_planes > YUVA_MAX_PLANES {
        return false;
    }
    let mut p_arr = [false; YUVA_MAX_PLANES];
    let mut m_arr = [false; YUVA_MAX_PLANES];
    let p_sl = slice::from_raw_parts(present, num_planes);
    let m_sl = slice::from_raw_parts(mipmapped, num_planes);
    p_arr[..num_planes].copy_from_slice(p_sl);
    m_arr[..num_planes].copy_from_slice(m_sl);
    match proxies::validate_yuva_proxies_mipmapped(num_planes, &p_arr, &m_arr) {
        Some(all) => {
            if !out_all_mipmapped.is_null() {
                *out_all_mipmapped = all;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_yuva_validate_views(
    num_planes: usize,
    present: *const bool,
    origins: *const i32,
    mipmapped: *const bool,
    out_all_mipmapped: *mut bool,
) -> bool {
    if present.is_null() || origins.is_null() || mipmapped.is_null() || num_planes > YUVA_MAX_PLANES
    {
        return false;
    }
    let mut p_arr = [false; YUVA_MAX_PLANES];
    let mut o_arr = [0i32; YUVA_MAX_PLANES];
    let mut m_arr = [false; YUVA_MAX_PLANES];
    p_arr[..num_planes].copy_from_slice(slice::from_raw_parts(present, num_planes));
    o_arr[..num_planes].copy_from_slice(slice::from_raw_parts(origins, num_planes));
    m_arr[..num_planes].copy_from_slice(slice::from_raw_parts(mipmapped, num_planes));
    match proxies::validate_yuva_views(num_planes, &p_arr, &o_arr, &m_arr) {
        Some(all) => {
            if !out_all_mipmapped.is_null() {
                *out_all_mipmapped = all;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_yuva_remap_swizzles(
    planes: *mut i32,
    channels: *mut i32,
    plane_swizzle_keys: *const u16,
) -> bool {
    if planes.is_null() || channels.is_null() || plane_swizzle_keys.is_null() {
        return false;
    }
    let pl = slice::from_raw_parts_mut(planes, YUVA_CHANNEL_COUNT);
    let ch = slice::from_raw_parts_mut(channels, YUVA_CHANNEL_COUNT);
    let sw = slice::from_raw_parts(plane_swizzle_keys, YUVA_MAX_PLANES);
    let mut locs = [YuvaLocation {
        plane: -1,
        channel: 0,
    }; YUVA_CHANNEL_COUNT];
    for i in 0..YUVA_CHANNEL_COUNT {
        locs[i] = YuvaLocation {
            plane: pl[i],
            channel: ch[i],
        };
    }
    let sw_arr: [u16; YUVA_MAX_PLANES] = [sw[0], sw[1], sw[2], sw[3]];
    if !proxies::remap_yuva_locations_through_swizzles(&mut locs, &sw_arr) {
        return false;
    }
    for i in 0..YUVA_CHANNEL_COUNT {
        pl[i] = locs[i].plane;
        ch[i] = locs[i].channel;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_provider_resolve_mipmap(
    width: i32,
    height: i32,
    requested_mipmapped: bool,
    out_mipmapped: *mut bool,
    out_status: *mut u8,
) {
    let (m, s) =
        proxies::resolve_create_proxy_mipmap(ISize { width, height }, requested_mipmapped);
    if !out_mipmapped.is_null() {
        *out_mipmapped = m;
    }
    if !out_status.is_null() {
        *out_status = s as u8;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_provider_should_mip_bitmap(
    width: i32,
    height: i32,
    requested_mipmapped: bool,
) -> bool {
    proxies::should_create_mipped_proxy_from_bitmap(ISize { width, height }, requested_mipmapped)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_provider_validate_promise(
    abandoned: bool,
    width: i32,
    height: i32,
    max_texture_size: i32,
    is_texturable: bool,
    mipmapped: bool,
    out_status: *mut u8,
) -> bool {
    match proxies::validate_promise_proxy_params(
        abandoned,
        ISize { width, height },
        max_texture_size,
        is_texturable,
        mipmapped,
    ) {
        Some(s) => {
            if !out_status.is_null() {
                *out_status = s as u8;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_provider_validate_lazy(
    abandoned: bool,
    format_valid: bool,
    backend_matches: bool,
    width: i32,
    height: i32,
    max_texture_size: i32,
) -> bool {
    proxies::validate_create_lazy_proxy(
        abandoned,
        format_valid,
        backend_matches,
        ISize { width, height },
        max_texture_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_proxy_provider_validate_lazy_rt(
    abandoned: bool,
    width: i32,
    height: i32,
    max_render_target_size: i32,
) -> bool {
    proxies::validate_create_lazy_rt_proxy(
        abandoned,
        ISize { width, height },
        max_render_target_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_resource_memory_dump_category(
    has_unique_key: bool,
    unique_key_tag: *const c_char,
) -> *const c_char {
    static SCRATCH: &[u8] = b"Scratch\0";
    static OTHER: &[u8] = b"Other\0";
    if !has_unique_key {
        return SCRATCH.as_ptr() as *const c_char;
    }
    if unique_key_tag.is_null() {
        OTHER.as_ptr() as *const c_char
    } else {
        unique_key_tag
    }
}
