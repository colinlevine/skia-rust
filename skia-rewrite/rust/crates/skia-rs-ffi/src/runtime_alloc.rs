//! C++/Rust FFI boundary for `skia-rs-runtime-alloc` (Phase 6A.1).
//!
//! Backs all 9 runtime/allocator files:
//! `SkMemory_malloc.cpp`, `SkMalloc.cpp`, `SkContainers.cpp`, `SkTDArray.cpp`,
//! `SkTSearch.cpp`, `SkArenaAlloc.cpp`, `SkBlockAllocator.cpp`, `SkDeque.cpp`,
//! and `SkUtils.cpp`.
//!
//! All `#[repr(C)]` types use the unique `RuntimeAlloc*` prefix so
//! `tools/gen_ffi_headers` has zero global type-name collisions.

use std::ffi::{c_char, c_void};
use std::mem::size_of;
use std::ptr;

use skia_rs_runtime_alloc::arena_alloc;
use skia_rs_runtime_alloc::block_alloc::{self, BlockGrowthPolicy, BlockGrowthState};
use skia_rs_runtime_alloc::containers::ContainerAllocator;
use skia_rs_runtime_alloc::deque::{self, DequePopStep, DequePushStep};
use skia_rs_runtime_alloc::malloc;
use skia_rs_runtime_alloc::td_array;
use skia_rs_runtime_alloc::tsearch;
use skia_rs_runtime_alloc::utils;

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn calloc(nmemb: usize, size: usize) -> *mut c_void;
    fn realloc(ptr: *mut c_void, size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
    fn abort() -> !;
    fn strlen(s: *const c_char) -> usize;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    fn malloc_good_size(size: usize) -> usize;
}

#[inline]
unsafe fn malloc_flags_inner(size: usize, flags: u32) -> *mut c_void {
    let p = if malloc::flags_zero_initialize(flags) {
        calloc(size, 1)
    } else {
        malloc(size)
    };
    if malloc::flags_throw(flags) && malloc::is_oom_failure(size, p.is_null()) {
        abort();
    }
    p
}

#[inline]
unsafe fn malloc_throw_inner(size: usize) -> *mut c_void {
    malloc_flags_inner(size, malloc::MALLOC_THROW)
}

#[inline]
unsafe fn realloc_throw_inner(addr: *mut c_void, size: usize) -> *mut c_void {
    if size == 0 {
        if !addr.is_null() {
            free(addr);
        }
        return ptr::null_mut();
    }
    let p = realloc(addr, size);
    if malloc::is_oom_failure(size, p.is_null()) {
        abort();
    }
    p
}

#[inline]
unsafe fn good_size_inner(size: usize, min_align: usize) -> usize {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        let _ = min_align;
        malloc_good_size(size).max(size)
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        malloc::malloc_good_size(size, min_align)
    }
}

// ===========================================================================
// Exported #[repr(C)] types (strictly `RuntimeAlloc*` prefixed)
// ===========================================================================

#[repr(C)]
pub struct RuntimeAllocSpan {
    pub data: *mut c_void,
    pub size: usize,
}

#[repr(C)]
pub struct RuntimeAllocTDStorage {
    pub size_of_t: i32,
    pub storage: *mut u8,
    pub capacity: i32,
    pub size: i32,
}

#[repr(C)]
pub struct RuntimeAllocArenaFooterPlan {
    pub needs_new_block: bool,
    pub needs_skip_footer: bool,
    pub obj_start: usize,
    pub total_size: u32,
    pub skip_bytes: u32,
}

#[repr(C)]
pub struct RuntimeAllocBlockGrowthState {
    pub policy: u32,
    pub n0: u32,
    pub n1: u32,
}

#[repr(C)]
pub struct RuntimeAllocDequeBlock {
    pub next: *mut RuntimeAllocDequeBlock,
    pub prev: *mut RuntimeAllocDequeBlock,
    pub begin: *mut u8,
    pub end: *mut u8,
    pub stop: *mut u8,
}

#[repr(C)]
pub struct RuntimeAllocDequeState {
    pub front: *mut c_void,
    pub back: *mut c_void,
    pub front_block: *mut RuntimeAllocDequeBlock,
    pub back_block: *mut RuntimeAllocDequeBlock,
    pub elem_size: usize,
    pub initial_storage: *mut c_void,
    pub count: i32,
    pub alloc_count: i32,
}

#[repr(C)]
pub struct RuntimeAllocDequeIter {
    pub cur_block: *mut RuntimeAllocDequeBlock,
    pub pos: *mut u8,
    pub elem_size: usize,
}

// ===========================================================================
// 1 & 2. SkMemory_malloc & SkMalloc
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_free(p: *mut c_void) {
    if !p.is_null() {
        free(p);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_malloc_flags(
    size: usize,
    flags: u32,
) -> *mut c_void {
    malloc_flags_inner(size, flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_realloc_throw(
    addr: *mut c_void,
    size: usize,
) -> *mut c_void {
    realloc_throw_inner(addr, size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_malloc_good_size(
    size: usize,
    min_align: usize,
) -> usize {
    good_size_inner(size, min_align)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_safe_mul(count: usize, elem_size: usize) -> usize {
    malloc::safe_mul(count, elem_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_calloc_array_throw(
    count: usize,
    elem_size: usize,
) -> *mut c_void {
    let total = malloc::safe_mul(count, elem_size);
    malloc_flags_inner(total, malloc::MALLOC_THROW | malloc::MALLOC_ZERO_INITIALIZE)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_malloc_array_throw(
    count: usize,
    elem_size: usize,
) -> *mut c_void {
    let total = malloc::safe_mul(count, elem_size);
    malloc_throw_inner(total)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_realloc_array_throw(
    buffer: *mut c_void,
    count: usize,
    elem_size: usize,
) -> *mut c_void {
    let total = malloc::safe_mul(count, elem_size);
    realloc_throw_inner(buffer, total)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_malloc_array_canfail(
    count: usize,
    elem_size: usize,
) -> *mut c_void {
    let total = malloc::safe_mul(count, elem_size);
    malloc_flags_inner(total, 0)
}

// ===========================================================================
// 3. SkContainers
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_container_round_up_capacity(
    max_capacity: i64,
    capacity: i64,
) -> usize {
    ContainerAllocator::new(1, max_capacity).round_up_capacity(capacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_container_growth_factor_capacity(
    max_capacity: i64,
    capacity: i32,
    growth_factor: f64,
) -> usize {
    ContainerAllocator::new(1, max_capacity).growth_factor_capacity(capacity, growth_factor)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_container_allocate(
    size_of_t: usize,
    max_capacity: i64,
    capacity: i32,
    growth_factor: f64,
    min_align: usize,
) -> RuntimeAllocSpan {
    let alloc = ContainerAllocator::new(size_of_t, max_capacity);
    let byte_size = match alloc.plan_allocate_bytes(capacity, growth_factor) {
        Some(bytes) => bytes,
        None => abort(),
    };
    skia_rs_runtime_alloc_allocate_throw(byte_size, min_align)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_allocate_canfail(
    size: usize,
    min_align: usize,
) -> RuntimeAllocSpan {
    if size == 0 {
        return RuntimeAllocSpan {
            data: ptr::null_mut(),
            size: 0,
        };
    }
    let adjusted = good_size_inner(size, min_align);
    let p = malloc_flags_inner(adjusted, 0);
    RuntimeAllocSpan {
        data: p,
        size: if p.is_null() { 0 } else { adjusted },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_allocate_throw(
    size: usize,
    min_align: usize,
) -> RuntimeAllocSpan {
    if size == 0 {
        return RuntimeAllocSpan {
            data: ptr::null_mut(),
            size: 0,
        };
    }
    let adjusted = good_size_inner(size, min_align);
    let p = malloc_throw_inner(adjusted);
    if p.is_null() {
        abort();
    }
    RuntimeAllocSpan {
        data: p,
        size: adjusted,
    }
}

// ===========================================================================
// 4. SkTDArray (SkTDStorage)
// ===========================================================================

#[inline]
unsafe fn td_safe_bytes_or_die(n: i32, size_of_t: i32) -> usize {
    match td_array::td_safe_bytes(n, size_of_t) {
        Some(b) => b,
        None => abort(),
    }
}

#[inline]
unsafe fn td_calc_size_or_die(current_size: i32, delta: i32) -> i32 {
    match td_array::td_calculate_size(current_size, delta) {
        Some(s) => s,
        None => abort(),
    }
}

#[inline]
unsafe fn td_reserve_inner(s: &mut RuntimeAllocTDStorage, new_capacity: i32) {
    if new_capacity > s.capacity {
        let expanded = td_array::td_expanded_capacity(new_capacity, s.size_of_t);
        s.capacity = expanded;
        let new_bytes = td_safe_bytes_or_die(s.capacity, s.size_of_t);
        s.storage = realloc_throw_inner(s.storage as *mut c_void, new_bytes) as *mut u8;
    }
}

#[inline]
unsafe fn td_resize_inner(s: &mut RuntimeAllocTDStorage, new_size: i32) {
    if new_size > s.capacity {
        td_reserve_inner(s, new_size);
    }
    s.size = new_size;
}

#[inline]
unsafe fn td_move_tail_inner(
    s: &mut RuntimeAllocTDStorage,
    dst_index: i32,
    tail_start: i32,
    tail_end: i32,
) {
    if let Some(plan) = td_array::td_move_tail_plan(dst_index, tail_start, tail_end, s.size_of_t) {
        ptr::copy(
            s.storage.add(plan.src_byte_offset),
            s.storage.add(plan.dst_byte_offset),
            plan.byte_len,
        );
    }
}

#[inline]
unsafe fn td_copy_src_inner(
    s: &mut RuntimeAllocTDStorage,
    dst_index: i32,
    src: *const c_void,
    count: i32,
) {
    if count > 0 {
        let elem = s.size_of_t as usize;
        let dst = s.storage.add((dst_index as usize) * elem);
        let bytes = (count as usize) * elem;
        ptr::copy(src as *const u8, dst, bytes);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_expanded_capacity(
    new_capacity: i32,
    size_of_t: i32,
) -> i32 {
    td_array::td_expanded_capacity(new_capacity, size_of_t)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_calculate_size(
    current_size: i32,
    delta: i32,
    out_size: *mut i32,
) -> bool {
    match td_array::td_calculate_size(current_size, delta) {
        Some(v) => {
            if !out_size.is_null() {
                *out_size = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_safe_bytes(
    n: i32,
    size_of_t: i32,
    out_bytes: *mut usize,
) -> bool {
    match td_array::td_safe_bytes(n, size_of_t) {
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
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_init_copy(
    dst: *mut RuntimeAllocTDStorage,
    src: *const c_void,
    size: i32,
) {
    if dst.is_null() || size <= 0 {
        return;
    }
    let s = &mut *dst;
    let storage_size = td_safe_bytes_or_die(size, s.size_of_t);
    let buf = malloc_throw_inner(storage_size) as *mut u8;
    if storage_size > 0 && !src.is_null() {
        ptr::copy_nonoverlapping(src as *const u8, buf, storage_size);
    }
    s.storage = buf;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_copy_assign(
    dst: *mut RuntimeAllocTDStorage,
    src: *const RuntimeAllocTDStorage,
) {
    if dst.is_null() || src.is_null() || (dst as *const RuntimeAllocTDStorage) == src {
        return;
    }
    let d = &mut *dst;
    let s = &*src;
    if s.size <= d.capacity {
        d.size = s.size;
        if d.size > 0 {
            let bytes = (s.size as usize) * (s.size_of_t as usize);
            ptr::copy_nonoverlapping(s.storage, d.storage, bytes);
        }
    } else {
        let new_bytes = td_safe_bytes_or_die(s.size, s.size_of_t);
        let new_buf = if s.size > 0 {
            let buf = malloc_throw_inner(new_bytes) as *mut u8;
            ptr::copy_nonoverlapping(s.storage, buf, new_bytes);
            buf
        } else {
            ptr::null_mut()
        };
        if !d.storage.is_null() {
            free(d.storage as *mut c_void);
        }
        d.storage = new_buf;
        d.capacity = s.size;
        d.size = s.size;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_destroy(storage: *mut RuntimeAllocTDStorage) {
    if storage.is_null() {
        return;
    }
    let s = &mut *storage;
    if !s.storage.is_null() {
        free(s.storage as *mut c_void);
        s.storage = ptr::null_mut();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_resize(
    storage: *mut RuntimeAllocTDStorage,
    new_size: i32,
) {
    if storage.is_null() {
        return;
    }
    td_resize_inner(&mut *storage, new_size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_reserve(
    storage: *mut RuntimeAllocTDStorage,
    new_capacity: i32,
) {
    if storage.is_null() {
        return;
    }
    td_reserve_inner(&mut *storage, new_capacity);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_shrink_to_fit(
    storage: *mut RuntimeAllocTDStorage,
) {
    if storage.is_null() {
        return;
    }
    let s = &mut *storage;
    if s.capacity != s.size {
        s.capacity = s.size;
        if s.capacity > 0 {
            let bytes = td_safe_bytes_or_die(s.capacity, s.size_of_t);
            s.storage = realloc_throw_inner(s.storage as *mut c_void, bytes) as *mut u8;
        } else {
            if !s.storage.is_null() {
                free(s.storage as *mut c_void);
            }
            s.storage = ptr::null_mut();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_erase(
    storage: *mut RuntimeAllocTDStorage,
    index: i32,
    count: i32,
) {
    if storage.is_null() || count <= 0 {
        return;
    }
    let s = &mut *storage;
    let new_count = td_calc_size_or_die(s.size, -count);
    let old_size = s.size;
    td_move_tail_inner(s, index, index + count, old_size);
    td_resize_inner(s, new_count);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_remove_shuffle(
    storage: *mut RuntimeAllocTDStorage,
    index: i32,
) {
    if storage.is_null() {
        return;
    }
    let s = &mut *storage;
    let new_count = td_calc_size_or_die(s.size, -1);
    let old_size = s.size;
    td_move_tail_inner(s, index, old_size - 1, old_size);
    td_resize_inner(s, new_count);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_insert(
    storage: *mut RuntimeAllocTDStorage,
    index: i32,
    count: i32,
    src: *const c_void,
) -> *mut c_void {
    if storage.is_null() {
        return ptr::null_mut();
    }
    let s = &mut *storage;
    if count > 0 {
        let old_count = s.size;
        let new_count = td_calc_size_or_die(s.size, count);
        td_resize_inner(s, new_count);
        td_move_tail_inner(s, index + count, index, old_count);
        if !src.is_null() {
            td_copy_src_inner(s, index, src, count);
        }
    }
    if s.storage.is_null() {
        ptr::null_mut()
    } else {
        s.storage.add((index as usize) * (s.size_of_t as usize)) as *mut c_void
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_append_count(
    storage: *mut RuntimeAllocTDStorage,
    count: i32,
) {
    if storage.is_null() {
        return;
    }
    let s = &mut *storage;
    if td_array::td_can_append_in_place(s.size, s.capacity, count) {
        s.size += count;
    } else {
        let idx = s.size;
        let _ = skia_rs_runtime_alloc_td_insert(storage, idx, count, ptr::null());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_equals(
    a: *const RuntimeAllocTDStorage,
    b: *const RuntimeAllocTDStorage,
) -> bool {
    if a.is_null() || b.is_null() {
        return a == b;
    }
    let sa = &*a;
    let sb = &*b;
    if sa.size != sb.size {
        return false;
    }
    if sa.size == 0 {
        return true;
    }
    let bytes = (sa.size as usize) * (sa.size_of_t as usize);
    let slice_a = std::slice::from_raw_parts(sa.storage, bytes);
    let slice_b = std::slice::from_raw_parts(sb.storage, bytes);
    slice_a == slice_b
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_move_tail(
    storage: *mut RuntimeAllocTDStorage,
    dst_index: i32,
    tail_start: i32,
    tail_end: i32,
) {
    if storage.is_null() {
        return;
    }
    td_move_tail_inner(&mut *storage, dst_index, tail_start, tail_end);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_td_copy_src(
    storage: *mut RuntimeAllocTDStorage,
    dst_index: i32,
    src: *const c_void,
    count: i32,
) {
    if storage.is_null() || src.is_null() {
        return;
    }
    td_copy_src_inner(&mut *storage, dst_index, src, count);
}

// ===========================================================================
// 5. SkTSearch (SkStrSearch, SkStrLCSearch, SkAutoAsciiToLC)
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_str_search(
    base: *const c_void,
    count: i32,
    target: *const c_char,
    target_len: usize,
    elem_size: usize,
) -> i32 {
    if count <= 0 || base.is_null() {
        return !0;
    }
    let target_bytes = if target_len == 0 || target.is_null() {
        &[]
    } else {
        std::slice::from_raw_parts(target as *const u8, target_len)
    };
    tsearch::str_search_by(count, target_bytes, |idx| {
        let slot = (base as *const u8).add(idx * elem_size) as *const *const c_char;
        let elem_ptr = ptr::read_unaligned(slot);
        let elem_len = strlen(elem_ptr);
        std::slice::from_raw_parts(elem_ptr as *const u8, elem_len)
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_str_lc_search(
    base: *const c_void,
    count: i32,
    target: *const c_char,
    target_len: usize,
    elem_size: usize,
) -> i32 {
    if count <= 0 || base.is_null() {
        return !0;
    }
    let target_bytes = if target_len == 0 || target.is_null() {
        &[]
    } else {
        std::slice::from_raw_parts(target as *const u8, target_len)
    };
    tsearch::str_lc_search_by(count, target_bytes, |idx| {
        let slot = (base as *const u8).add(idx * elem_size) as *const *const c_char;
        let elem_ptr = ptr::read_unaligned(slot);
        let elem_len = strlen(elem_ptr);
        std::slice::from_raw_parts(elem_ptr as *const u8, elem_len)
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_ascii_to_lc(
    src: *const c_char,
    len: usize,
    inline_buf: *mut c_char,
    inline_cap: usize,
    out_lc: *mut *mut c_char,
    out_len: *mut usize,
) {
    let actual_len = if (len as isize) < 0 {
        if src.is_null() {
            0
        } else {
            strlen(src)
        }
    } else {
        len
    };
    if !out_len.is_null() {
        *out_len = actual_len;
    }

    let dst = if actual_len <= inline_cap {
        inline_buf
    } else {
        let alloc_bytes = match actual_len.checked_add(1) {
            Some(v) => v,
            None => abort(),
        };
        malloc_throw_inner(alloc_bytes) as *mut c_char
    };

    if !out_lc.is_null() {
        *out_lc = dst;
    }

    if actual_len > 0 && !src.is_null() && !dst.is_null() {
        let src_slice = std::slice::from_raw_parts(src as *const u8, actual_len);
        let dst_slice = std::slice::from_raw_parts_mut(dst as *mut u8, actual_len);
        tsearch::ascii_to_lower_into(src_slice, dst_slice);
    }
    if !dst.is_null() {
        *dst.add(actual_len) = 0;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_ascii_to_lc_free(
    lc: *mut c_char,
    inline_buf: *const c_char,
) {
    if !lc.is_null() && (lc as *const c_char) != inline_buf {
        free(lc as *mut c_void);
    }
}

// ===========================================================================
// 6. SkArenaAlloc
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_arena_initial_block_valid(
    size: usize,
    footer_size: usize,
) -> bool {
    arena_alloc::arena_initial_block_valid(size, footer_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_arena_compute_block_size(
    size: u32,
    alignment: u32,
    min_allocation_size: u32,
    footer_size: u32,
    ptr_size: u32,
    out_size: *mut u32,
) -> bool {
    match arena_alloc::arena_compute_block_size(
        size,
        alignment,
        min_allocation_size,
        footer_size,
        ptr_size,
    ) {
        Some(alloc_size) => {
            if !out_size.is_null() {
                *out_size = alloc_size;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_arena_plan_object_with_footer(
    cursor_addr: usize,
    dtor_cursor_addr: usize,
    end_addr: usize,
    size_including_footer: u32,
    alignment: u32,
    footer_size: u32,
) -> RuntimeAllocArenaFooterPlan {
    match arena_alloc::arena_plan_object_with_footer(
        cursor_addr,
        dtor_cursor_addr,
        end_addr,
        size_including_footer,
        alignment,
        footer_size,
    ) {
        Some(plan) => RuntimeAllocArenaFooterPlan {
            needs_new_block: plan.needs_new_block,
            needs_skip_footer: plan.needs_skip_footer,
            obj_start: plan.obj_start,
            total_size: plan.total_size,
            skip_bytes: plan.skip_bytes,
        },
        None => abort(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_arena_is_empty(
    cursor_addr: usize,
    first_block_addr: usize,
    footer_size: usize,
) -> bool {
    arena_alloc::arena_is_empty(cursor_addr, first_block_addr, footer_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_arena_skip_pod(
    footer_end: *mut u8,
    footer_size: usize,
) -> *mut u8 {
    let obj_end = footer_end.sub(footer_size + size_of::<u32>());
    let skip = ptr::read_unaligned(obj_end as *const u32);
    obj_end.sub(skip as usize)
}

// ===========================================================================
// 7. SkBlockAllocator
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_block_encode_increment(
    block_increment_bytes: usize,
    address_align: usize,
) -> u16 {
    block_alloc::block_encode_increment(block_increment_bytes, address_align)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_block_initial_growth(
    policy: u32,
) -> RuntimeAllocBlockGrowthState {
    let st = BlockGrowthState::initial(BlockGrowthPolicy::from_raw(policy));
    RuntimeAllocBlockGrowthState {
        policy: st.policy as u32,
        n0: st.n0,
        n1: st.n1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_block_next_size(
    state: *mut RuntimeAllocBlockGrowthState,
    block_increment: u16,
    address_align: i32,
    min_size: i32,
    max_size: i32,
) -> i32 {
    if state.is_null() {
        return block_alloc::block_align_alloc_size(min_size, address_align);
    }
    let raw = &mut *state;
    let mut st = BlockGrowthState {
        policy: BlockGrowthPolicy::from_raw(raw.policy),
        n0: raw.n0,
        n1: raw.n1,
    };
    let size = st.advance_and_compute_size(block_increment, address_align, min_size, max_size);
    raw.n0 = st.n0;
    raw.n1 = st.n1;
    size
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_block_undo_growth(
    state: *mut RuntimeAllocBlockGrowthState,
) {
    if state.is_null() {
        return;
    }
    let raw = &mut *state;
    let mut st = BlockGrowthState {
        policy: BlockGrowthPolicy::from_raw(raw.policy),
        n0: raw.n0,
        n1: raw.n1,
    };
    st.undo_growth();
    raw.n0 = st.n0;
    raw.n1 = st.n1;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_block_contains_ptr(
    block_addr: usize,
    data_start: i32,
    block_size: i32,
    ptr_addr: usize,
) -> bool {
    block_alloc::block_contains_ptr(block_addr, data_start, block_size, ptr_addr)
}

// ===========================================================================
// 8. SkDeque
// ===========================================================================

#[inline]
unsafe fn deque_block_start(b: *mut RuntimeAllocDequeBlock) -> *mut u8 {
    b.add(1) as *mut u8
}

#[inline]
unsafe fn deque_block_init(b: *mut RuntimeAllocDequeBlock, total_size: usize) {
    (*b).next = ptr::null_mut();
    (*b).prev = ptr::null_mut();
    (*b).begin = ptr::null_mut();
    (*b).end = ptr::null_mut();
    (*b).stop = (b as *mut u8).add(total_size);
}

#[inline]
unsafe fn deque_alloc_block_inner(
    elem_size: usize,
    alloc_count: i32,
) -> *mut RuntimeAllocDequeBlock {
    let total_size =
        match deque::deque_block_alloc_size(size_of::<RuntimeAllocDequeBlock>(), alloc_count, elem_size)
        {
            Some(sz) => sz,
            None => abort(),
        };
    let blk = malloc_throw_inner(total_size) as *mut RuntimeAllocDequeBlock;
    deque_block_init(blk, total_size);
    blk
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_init(
    state: *mut RuntimeAllocDequeState,
    elem_size: usize,
    storage: *mut c_void,
    storage_size: usize,
    alloc_count: i32,
) {
    if state.is_null() {
        return;
    }
    let s = &mut *state;
    s.elem_size = elem_size;
    s.initial_storage = storage;
    s.count = 0;
    s.alloc_count = alloc_count;
    s.front = ptr::null_mut();
    s.back = ptr::null_mut();

    if !storage.is_null()
        && deque::deque_initial_storage_fits(
            storage_size,
            size_of::<RuntimeAllocDequeBlock>(),
            elem_size,
        )
    {
        let blk = storage as *mut RuntimeAllocDequeBlock;
        deque_block_init(blk, storage_size);
        s.front_block = blk;
        s.back_block = blk;
    } else {
        s.front_block = ptr::null_mut();
        s.back_block = ptr::null_mut();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_destroy(state: *mut RuntimeAllocDequeState) {
    if state.is_null() {
        return;
    }
    let s = &mut *state;
    let mut head = s.front_block;
    let initial_head = s.initial_storage as *mut RuntimeAllocDequeBlock;
    while !head.is_null() {
        let next = (*head).next;
        if head != initial_head {
            free(head as *mut c_void);
        }
        head = next;
    }
    s.front_block = ptr::null_mut();
    s.back_block = ptr::null_mut();
    s.front = ptr::null_mut();
    s.back = ptr::null_mut();
    s.count = 0;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_push_front(
    state: *mut RuntimeAllocDequeState,
) -> *mut c_void {
    if state.is_null() {
        return ptr::null_mut();
    }
    let s = &mut *state;
    s.count += 1;

    if s.front_block.is_null() {
        s.front_block = deque_alloc_block_inner(s.elem_size, s.alloc_count);
        s.back_block = s.front_block;
    }

    let mut first = s.front_block;
    let begin: *mut u8 = match deque::deque_push_front_step(
        deque_block_start(first) as usize,
        (*first).stop as usize,
        (*first).begin as usize,
        (*first).end as usize,
        s.elem_size,
    ) {
        DequePushStep::InitChunk { .. } => {
            (*first).end = (*first).stop;
            (*first).stop.sub(s.elem_size)
        }
        DequePushStep::InPlace { .. } => (*first).begin.sub(s.elem_size),
        DequePushStep::NeedNewBlock => {
            let new_first = deque_alloc_block_inner(s.elem_size, s.alloc_count);
            (*new_first).next = s.front_block;
            (*s.front_block).prev = new_first;
            s.front_block = new_first;
            first = new_first;
            (*first).end = (*first).stop;
            (*first).stop.sub(s.elem_size)
        }
    };

    (*first).begin = begin;
    if s.front.is_null() {
        s.front = begin as *mut c_void;
        s.back = begin as *mut c_void;
    } else {
        s.front = begin as *mut c_void;
    }
    begin as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_push_back(
    state: *mut RuntimeAllocDequeState,
) -> *mut c_void {
    if state.is_null() {
        return ptr::null_mut();
    }
    let s = &mut *state;
    s.count += 1;

    if s.back_block.is_null() {
        s.back_block = deque_alloc_block_inner(s.elem_size, s.alloc_count);
        s.front_block = s.back_block;
    }

    let mut last = s.back_block;
    let (new_end, elem): (*mut u8, *mut u8) = match deque::deque_push_back_step(
        deque_block_start(last) as usize,
        (*last).stop as usize,
        (*last).begin as usize,
        (*last).end as usize,
        s.elem_size,
    ) {
        DequePushStep::InitChunk { .. } => {
            let start = deque_block_start(last);
            (*last).begin = start;
            (start.add(s.elem_size), start)
        }
        DequePushStep::InPlace { .. } => {
            let cur_end = (*last).end;
            (cur_end.add(s.elem_size), cur_end)
        }
        DequePushStep::NeedNewBlock => {
            let new_last = deque_alloc_block_inner(s.elem_size, s.alloc_count);
            (*new_last).prev = s.back_block;
            (*s.back_block).next = new_last;
            s.back_block = new_last;
            last = new_last;
            let start = deque_block_start(last);
            (*last).begin = start;
            (start.add(s.elem_size), start)
        }
    };

    (*last).end = new_end;
    if s.back.is_null() {
        s.front = elem as *mut c_void;
        s.back = elem as *mut c_void;
    } else {
        s.back = elem as *mut c_void;
    }
    elem as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_pop_front(
    state: *mut RuntimeAllocDequeState,
) {
    if state.is_null() {
        return;
    }
    let s = &mut *state;
    s.count -= 1;

    let mut first = s.front_block;
    if (*first).begin.is_null() {
        first = (*first).next;
        (*first).prev = ptr::null_mut();
        let old = s.front_block;
        if (old as *mut c_void) != s.initial_storage {
            free(old as *mut c_void);
        }
        s.front_block = first;
    }

    match deque::deque_pop_front_step(
        (*first).begin as usize,
        (*first).end as usize,
        s.elem_size,
    ) {
        DequePopStep::NonEmpty { .. } => {
            let next_begin = (*first).begin.add(s.elem_size);
            (*first).begin = next_begin;
            s.front = next_begin as *mut c_void;
        }
        DequePopStep::BecameEmpty => {
            (*first).begin = ptr::null_mut();
            (*first).end = ptr::null_mut();
            if (*first).next.is_null() {
                s.front = ptr::null_mut();
                s.back = ptr::null_mut();
            } else {
                s.front = (*(*first).next).begin as *mut c_void;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_pop_back(state: *mut RuntimeAllocDequeState) {
    if state.is_null() {
        return;
    }
    let s = &mut *state;
    s.count -= 1;

    let mut last = s.back_block;
    if (*last).end.is_null() {
        last = (*last).prev;
        (*last).next = ptr::null_mut();
        let old = s.back_block;
        if (old as *mut c_void) != s.initial_storage {
            free(old as *mut c_void);
        }
        s.back_block = last;
    }

    match deque::deque_pop_back_step((*last).begin as usize, (*last).end as usize, s.elem_size) {
        DequePopStep::NonEmpty { .. } => {
            let next_end = (*last).end.sub(s.elem_size);
            (*last).end = next_end;
            s.back = next_end.sub(s.elem_size) as *mut c_void;
        }
        DequePopStep::BecameEmpty => {
            (*last).begin = ptr::null_mut();
            (*last).end = ptr::null_mut();
            if (*last).prev.is_null() {
                s.front = ptr::null_mut();
                s.back = ptr::null_mut();
            } else {
                s.back = (*(*last).prev).end.sub(s.elem_size) as *mut c_void;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_num_blocks_allocated(
    state: *const RuntimeAllocDequeState,
) -> i32 {
    if state.is_null() {
        return 0;
    }
    let mut num_blocks = 0i32;
    let mut cur = (*state).front_block;
    while !cur.is_null() {
        num_blocks += 1;
        cur = (*cur).next;
    }
    num_blocks
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_allocate_block(
    elem_size: usize,
    alloc_count: i32,
) -> *mut RuntimeAllocDequeBlock {
    deque_alloc_block_inner(elem_size, alloc_count)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_free_block(
    block: *mut RuntimeAllocDequeBlock,
) {
    if !block.is_null() {
        free(block as *mut c_void);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_iter_reset(
    iter: *mut RuntimeAllocDequeIter,
    state: *const RuntimeAllocDequeState,
    from_back: bool,
) {
    if iter.is_null() || state.is_null() {
        return;
    }
    let it = &mut *iter;
    let s = &*state;
    it.elem_size = s.elem_size;

    if !from_back {
        let mut cur = s.front_block;
        while !cur.is_null() && (*cur).begin.is_null() {
            cur = (*cur).next;
        }
        it.cur_block = cur;
        it.pos = if !cur.is_null() {
            (*cur).begin
        } else {
            ptr::null_mut()
        };
    } else {
        let mut cur = s.back_block;
        while !cur.is_null() && (*cur).end.is_null() {
            cur = (*cur).prev;
        }
        it.cur_block = cur;
        it.pos = if !cur.is_null() {
            (*cur).end.sub(it.elem_size)
        } else {
            ptr::null_mut()
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_iter_next(
    iter: *mut RuntimeAllocDequeIter,
) -> *mut c_void {
    if iter.is_null() {
        return ptr::null_mut();
    }
    let it = &mut *iter;
    let pos = it.pos;
    if !pos.is_null() {
        let next = match deque::deque_iter_next_step(
            pos as usize,
            (*it.cur_block).end as usize,
            it.elem_size,
        ) {
            Some(_) => pos.add(it.elem_size),
            None => {
                loop {
                    it.cur_block = (*it.cur_block).next;
                    if it.cur_block.is_null() || !(*it.cur_block).begin.is_null() {
                        break;
                    }
                }
                if !it.cur_block.is_null() {
                    (*it.cur_block).begin
                } else {
                    ptr::null_mut()
                }
            }
        };
        it.pos = next;
    }
    pos as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_deque_iter_prev(
    iter: *mut RuntimeAllocDequeIter,
) -> *mut c_void {
    if iter.is_null() {
        return ptr::null_mut();
    }
    let it = &mut *iter;
    let pos = it.pos;
    if !pos.is_null() {
        let prev = match deque::deque_iter_prev_step(
            pos as usize,
            (*it.cur_block).begin as usize,
            it.elem_size,
        ) {
            Some(_) => pos.sub(it.elem_size),
            None => {
                loop {
                    it.cur_block = (*it.cur_block).prev;
                    if it.cur_block.is_null() || !(*it.cur_block).end.is_null() {
                        break;
                    }
                }
                if !it.cur_block.is_null() {
                    (*it.cur_block).end.sub(it.elem_size)
                } else {
                    ptr::null_mut()
                }
            }
        };
        it.pos = prev;
    }
    pos as *mut c_void
}

// ===========================================================================
// 9. SkUtils (SkHexadecimalDigits)
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_hex_digits_upper() -> *const c_char {
    utils::HEX_DIGITS_UPPER.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_hex_digits_lower() -> *const c_char {
    utils::HEX_DIGITS_LOWER.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_hex_digit_upper(nibble: u8) -> c_char {
    utils::hex_digit_upper(nibble) as c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_alloc_hex_digit_lower(nibble: u8) -> c_char {
    utils::hex_digit_lower(nibble) as c_char
}
