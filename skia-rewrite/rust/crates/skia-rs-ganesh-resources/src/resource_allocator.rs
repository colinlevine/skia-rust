//! Safe Rust port of `src/gpu/ganesh/GrResourceAllocator.cpp` and `GrResourceAllocator.h`.
//!
//! Implements Ganesh's linear-scan register-style GPU surface allocator:
//! - Usage interval collection, expansion, and sorted singly-linked interval lists
//!   (`insert_by_increasing_start`, `insert_by_increasing_end`, `pop_head`)
//! - Scratch-key free pool & unique-key register deduplication
//! - Recyclability predicates (`can_proxy_use_scratch`, `Register::is_recyclable`)
//! - Budget headroom computation across finished intervals
//! - Ordered instantiation & surface assignment planning.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU32, Ordering};

const FX_K: u64 = 0x517cc1b727220a95;

/// Safe, zero-dependency FxHasher optimized for pointer/integer keys and pre-hashed
/// `skgpu::ResourceKey` word slices (where `words[0]` is Skia's precomputed 32-bit hash).
#[derive(Default)]
pub struct FxHasher {
    hash: u64,
}

impl FxHasher {
    #[inline]
    fn mix(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(FX_K);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        // Fold upper 32 bits into lower 32 bits so aligned pointer keys have zero
        // low-bit clustering while preserving full top-7-bit SwissTable H2 entropy.
        self.hash ^ (self.hash >> 32)
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        // For `KeyWords` / `[u32]` (`skgpu::ResourceKey`), `words[0]` is already
        // Skia's precomputed 32-bit checksum hash — mix it directly in O(1).
        if bytes.len() >= 4 {
            let w0 = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            self.mix(w0 as u64);
        } else {
            for &b in bytes {
                self.mix(b as u64);
            }
        }
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.mix(i as u64);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.mix(i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.mix(i as u64);
    }
}

/// `BuildHasher` for [`FxHasher`].
#[derive(Copy, Clone, Debug, Default)]
pub struct FxBuildHasher;

impl BuildHasher for FxBuildHasher {
    type Hasher = FxHasher;

    #[inline]
    fn build_hasher(&self) -> FxHasher {
        FxHasher { hash: 0 }
    }
}

/// Fast non-cryptographic `HashMap` backed by [`FxHasher`].
pub type FxHashMap<K, V> = HashMap<K, V, FxBuildHasher>;

/// Inline small-key storage matching `skgpu::ResourceKey` (hash + domain/size + data words).
///
/// Keys of up to 8 `u32` words (covering virtually all scratch and unique keys in Ganesh)
/// are stored inline with zero heap allocation, and `Borrow<[u32]>` enables zero-alloc
/// hash-map lookups directly from raw `&[u32]` slices.
#[derive(Clone, Debug)]
pub enum KeyWords {
    Inline { len: u8, buf: [u32; 8] },
    Heap(Box<[u32]>),
}

impl Default for KeyWords {
    #[inline]
    fn default() -> Self {
        Self::Inline { len: 0, buf: [0; 8] }
    }
}

impl KeyWords {
    #[inline]
    pub fn as_slice(&self) -> &[u32] {
        match self {
            Self::Inline { len, buf } => &buf[..(*len as usize)],
            Self::Heap(words) => words,
        }
    }

    #[inline]
    pub fn is_valid_raw(words: &[u32]) -> bool {
        words.len() >= 2 && (words[1] & 0xffff) != 0
    }

    #[inline]
    pub fn is_valid(&self) -> bool {
        Self::is_valid_raw(self.as_slice())
    }

    #[inline]
    pub fn from_raw(words: &[u32]) -> Self {
        if Self::is_valid_raw(words) {
            if words.len() <= 8 {
                let mut buf = [0u32; 8];
                buf[..words.len()].copy_from_slice(words);
                Self::Inline {
                    len: words.len() as u8,
                    buf,
                }
            } else {
                Self::Heap(words.into())
            }
        } else {
            Self::default()
        }
    }
}

impl PartialEq for KeyWords {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for KeyWords {}

impl Hash for KeyWords {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_slice().hash(state);
    }
}

impl Borrow<[u32]> for KeyWords {
    #[inline]
    fn borrow(&self) -> &[u32] {
        self.as_slice()
    }
}

/// Mirror of `GrResourceAllocator::ActualUse`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ActualUse {
    No = 0,
    Yes = 1,
}

/// Mirror of `GrResourceAllocator::AllowRecycling`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AllowRecycling {
    No = 0,
    Yes = 1,
}

/// Action returned by `ResourceAllocator::add_interval`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AddIntervalOutcome {
    /// Proxy was skipped (`canSkipResourceAllocator()`).
    Skipped,
    /// Proxy is read-only; caller must instantiate if lazy and record failure if it fails.
    ReadOnly,
    /// Existing interval for `proxy_id` was expanded/updated.
    Extended,
    /// New interval was created and inserted in increasing-start order.
    Inserted,
}

/// Exact port of `can_proxy_use_scratch(const GrCaps& caps, GrSurfaceProxy* proxy)`.
#[inline]
pub const fn can_proxy_use_scratch(reuse_scratch_textures: bool, is_render_target_proxy: bool) -> bool {
    reuse_scratch_textures || is_render_target_proxy
}

/// Exact port of `GrResourceAllocator::Register::isRecyclable`.
#[inline]
pub fn is_register_recyclable(
    reuse_scratch_textures: bool,
    is_render_target_proxy: bool,
    scratch_key_valid: bool,
    unique_key_valid: bool,
    ref_cnt_greater_than_known_uses: bool,
    allow_recycling: AllowRecycling,
) -> bool {
    if allow_recycling == AllowRecycling::No {
        return false;
    }
    if !can_proxy_use_scratch(reuse_scratch_textures, is_render_target_proxy) {
        return false;
    }
    if !scratch_key_valid {
        return false;
    }
    if unique_key_valid {
        return false;
    }
    !ref_cnt_greater_than_known_uses
}

/// A virtual register representing a future or cached GPU surface shared across non-overlapping
/// proxy usage intervals.
#[derive(Clone, Debug)]
pub struct Register {
    pub id: u32,
    pub originating_proxy_handle: usize,
    pub scratch_key: KeyWords,
    pub unique_key: KeyWords,
    pub existing_surface_handle: usize,
    pub accounted_for_in_budget: bool,
}

impl Register {
    fn next_id() -> u32 {
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            if id != 0 {
                return id;
            }
        }
    }

    pub fn new(
        originating_proxy_handle: usize,
        scratch_key: KeyWords,
        unique_key: KeyWords,
        existing_surface_handle: usize,
    ) -> Self {
        Self {
            id: Self::next_id(),
            originating_proxy_handle,
            scratch_key,
            unique_key,
            existing_surface_handle,
            accounted_for_in_budget: false,
        }
    }

    #[inline]
    pub fn has_existing_surface(&self) -> bool {
        self.existing_surface_handle != 0
    }
}

/// A proxy's usage interval `[start, end]` in linearized op-index space.
#[derive(Clone, Debug)]
pub struct Interval {
    pub unique_id: u32,
    pub proxy_id: u32,
    pub proxy_handle: usize,
    pub start: u32,
    pub end: u32,
    pub uses: u32,
    pub register_idx: Option<usize>,
    pub allow_recycling: AllowRecycling,
    next: Option<usize>,
}

impl Interval {
    fn next_id() -> u32 {
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            if id != 0 {
                return id;
            }
        }
    }

    pub fn new(proxy_id: u32, proxy_handle: usize, start: u32, end: u32) -> Self {
        Self {
            unique_id: Self::next_id(),
            proxy_id,
            proxy_handle,
            start,
            end,
            uses: 0,
            register_idx: None,
            allow_recycling: AllowRecycling::Yes,
            next: None,
        }
    }

    #[inline]
    pub fn extend_end(&mut self, new_end: u32) {
        if new_end > self.end {
            self.end = new_end;
        }
    }
}

/// Arena-indexed singly-linked list matching `GrResourceAllocator::IntervalList` exact ordering
/// and tie-breaking semantics.
#[derive(Clone, Debug, Default)]
pub struct IntervalList {
    head: Option<usize>,
    tail: Option<usize>,
}

impl IntervalList {
    #[inline]
    pub fn empty(&self) -> bool {
        debug_assert_eq!(self.head.is_some(), self.tail.is_some());
        self.head.is_none()
    }

    #[inline]
    pub fn peek_head(&self) -> Option<usize> {
        self.head
    }

    pub fn pop_head(&mut self, arena: &mut [Interval]) -> Option<usize> {
        let temp = self.head?;
        let next = arena[temp].next;
        self.head = next;
        if self.head.is_none() {
            self.tail = None;
        }
        arena[temp].next = None;
        Some(temp)
    }

    /// Exact port of `GrResourceAllocator::IntervalList::insertByIncreasingStart`.
    pub fn insert_by_increasing_start(&mut self, idx: usize, arena: &mut [Interval]) {
        debug_assert!(arena[idx].next.is_none());
        let start = arena[idx].start;
        match (self.head, self.tail) {
            (None, None) => {
                self.head = Some(idx);
                self.tail = Some(idx);
            }
            (Some(h), _) if start <= arena[h].start => {
                arena[idx].next = Some(h);
                self.head = Some(idx);
            }
            (_, Some(t)) if arena[t].start <= start => {
                arena[t].next = Some(idx);
                self.tail = Some(idx);
            }
            (Some(h), Some(_)) => {
                let mut prev = h;
                let mut next = arena[prev].next.expect("tail has larger start");
                while start > arena[next].start {
                    prev = next;
                    next = arena[next].next.expect("tail has larger start");
                }
                arena[idx].next = Some(next);
                arena[prev].next = Some(idx);
            }
            _ => unreachable!("IntervalList head/tail invariant violated"),
        }
    }

    /// Exact port of `GrResourceAllocator::IntervalList::insertByIncreasingEnd`.
    pub fn insert_by_increasing_end(&mut self, idx: usize, arena: &mut [Interval]) {
        debug_assert!(arena[idx].next.is_none());
        let end = arena[idx].end;
        match (self.head, self.tail) {
            (None, None) => {
                self.head = Some(idx);
                self.tail = Some(idx);
            }
            (Some(h), _) if end <= arena[h].end => {
                arena[idx].next = Some(h);
                self.head = Some(idx);
            }
            (_, Some(t)) if arena[t].end <= end => {
                arena[t].next = Some(idx);
                self.tail = Some(idx);
            }
            (Some(h), Some(_)) => {
                let mut prev = h;
                let mut next = arena[prev].next.expect("tail has larger end");
                while end > arena[next].end {
                    prev = next;
                    next = arena[next].next.expect("tail has larger end");
                }
                arena[idx].next = Some(next);
                arena[prev].next = Some(idx);
            }
            _ => unreachable!("IntervalList head/tail invariant violated"),
        }
    }

    /// Iterates interval indices in list order.
    pub fn iter<'a>(&self, arena: &'a [Interval]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut cur = self.head;
        while let Some(i) = cur {
            out.push(i);
            cur = arena[i].next;
        }
        out
    }
}

/// Multi-map free pool matching `SkTMultiMap<Register, ScratchKey>` LIFO insertion/removal behavior.
#[derive(Clone, Debug, Default)]
pub struct FreePool {
    buckets: FxHashMap<KeyWords, Vec<usize>>,
}

impl FreePool {
    pub fn insert(&mut self, key: KeyWords, reg_idx: usize) {
        self.buckets.entry(key).or_default().push(reg_idx);
    }

    pub fn find_and_remove<K: Borrow<[u32]> + ?Sized>(&mut self, key: &K) -> Option<usize> {
        let key_slice = key.borrow();
        let bucket = self.buckets.get_mut(key_slice)?;
        // SkTMultiMap inserts at head (or tail of list) and removes first match; pop matches LIFO
        // hot-register reuse.
        let val = bucket.pop();
        if bucket.is_empty() {
            self.buckets.remove(key_slice);
        }
        val
    }

    pub fn clear(&mut self) {
        self.buckets.clear();
    }

    pub fn count(&self) -> usize {
        self.buckets.values().map(|v| v.len()).sum()
    }
}

/// Snapshot of proxy properties queried by `plan_assignment` callbacks.
#[derive(Clone, Debug)]
pub struct PlanProxyQuery {
    pub is_instantiated: bool,
    pub is_lazy: bool,
    pub is_fully_lazy: bool,
    pub is_promise_proxy: bool,
    pub is_render_target_proxy: bool,
    pub unique_key: KeyWords,
    pub scratch_key: KeyWords,
}

/// Snapshot of proxy properties queried by `compute_budget_headroom`.
#[derive(Copy, Clone, Debug)]
pub struct BudgetProxyQuery {
    pub is_budgeted: bool,
    pub is_instantiated: bool,
    pub is_lazy: bool,
    pub gpu_memory_size: usize,
}

/// Assignment action emitted per finished interval during `assign()`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AssignStep {
    SkipInstantiated,
    DoLazyInstantiation {
        proxy_handle: usize,
    },
    InstantiateRegister {
        proxy_handle: usize,
        originating_proxy_handle: usize,
        existing_surface_handle: usize,
        register_idx: usize,
    },
}

/// Safe Rust linear-scan register-style GPU surface allocator (`GrResourceAllocator`).
#[derive(Clone, Debug, Default)]
pub struct ResourceAllocator {
    intervals: Vec<Interval>,
    registers: Vec<Register>,
    free_pool: FreePool,
    intvl_hash: FxHashMap<u32, usize>,
    intvl_list: IntervalList,
    active_intvls: IntervalList,
    finished_intvls: IntervalList,
    unique_key_registers: FxHashMap<KeyWords, usize>,
    failed_instantiation: bool,
    failed_non_promise_instantiation: bool,
}

impl ResourceAllocator {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn failed_instantiation(&self) -> bool {
        self.failed_instantiation
    }

    #[inline]
    pub fn failed_only_promise_instantiation(&self) -> bool {
        self.failed_instantiation && !self.failed_non_promise_instantiation
    }

    #[inline]
    pub fn record_failed_instantiation(&mut self, is_promise_proxy: bool) {
        self.failed_instantiation = true;
        if !is_promise_proxy {
            self.failed_non_promise_instantiation = true;
        }
    }

    /// Exact port of `GrResourceAllocator::addInterval`.
    pub fn add_interval(
        &mut self,
        proxy_id: u32,
        proxy_handle: usize,
        can_skip: bool,
        read_only: bool,
        start: u32,
        end: u32,
        actual_use: ActualUse,
        allow_recycling: AllowRecycling,
    ) -> AddIntervalOutcome {
        debug_assert!(start <= end);
        if can_skip {
            return AddIntervalOutcome::Skipped;
        }
        if read_only {
            return AddIntervalOutcome::ReadOnly;
        }
        if let Some(&idx) = self.intvl_hash.get(&proxy_id) {
            let intvl = &mut self.intervals[idx];
            if actual_use == ActualUse::Yes {
                intvl.uses += 1;
            }
            if allow_recycling == AllowRecycling::No {
                intvl.allow_recycling = AllowRecycling::No;
            }
            intvl.extend_end(end);
            return AddIntervalOutcome::Extended;
        }
        let mut new_intvl = Interval::new(proxy_id, proxy_handle, start, end);
        if actual_use == ActualUse::Yes {
            new_intvl.uses += 1;
        }
        if allow_recycling == AllowRecycling::No {
            new_intvl.allow_recycling = AllowRecycling::No;
        }
        let idx = self.intervals.len();
        self.intervals.push(new_intvl);
        self.intvl_list
            .insert_by_increasing_start(idx, &mut self.intervals);
        self.intvl_hash.insert(proxy_id, idx);
        AddIntervalOutcome::Inserted
    }

    /// Expires active intervals ending strictly before `cur_index` and returns recyclable registers
    /// to the free pool.
    pub fn expire<F>(&mut self, cur_index: u32, reuse_scratch_textures: bool, mut query_recycle: F)
    where
        F: FnMut(usize, u32) -> (bool, bool), // (proxy_handle, known_uses) -> (is_rt_proxy, ref_cnt_gt_known)
    {
        while let Some(head_idx) = self.active_intvls.peek_head() {
            if self.intervals[head_idx].end >= cur_index {
                break;
            }
            let idx = self
                .active_intvls
                .pop_head(&mut self.intervals)
                .expect("checked peek_head");
            let reg_idx = self.intervals[idx].register_idx;
            if let Some(r_idx) = reg_idx {
                let proxy_handle = self.intervals[idx].proxy_handle;
                let known_uses = self.intervals[idx].uses;
                let allow_recycling = self.intervals[idx].allow_recycling;
                let (is_rt_proxy, ref_cnt_gt) = query_recycle(proxy_handle, known_uses);
                let reg = &self.registers[r_idx];
                if is_register_recyclable(
                    reuse_scratch_textures,
                    is_rt_proxy,
                    reg.scratch_key.is_valid(),
                    reg.unique_key.is_valid(),
                    ref_cnt_gt,
                    allow_recycling,
                ) {
                    self.free_pool.insert(reg.scratch_key.clone(), r_idx);
                }
            }
            self.finished_intvls
                .insert_by_increasing_start(idx, &mut self.intervals);
        }
    }

    /// Finds an existing register (via unique key or free pool) or creates a new register.
    pub fn find_or_create_register<F>(
        &mut self,
        proxy_handle: usize,
        is_render_target_proxy: bool,
        unique_key: KeyWords,
        scratch_key: KeyWords,
        reuse_scratch_textures: bool,
        mut find_existing_surface: F,
    ) -> usize
    where
        F: FnMut(bool, usize) -> usize, // (by_scratch_key, proxy_handle) -> existing_surface_handle
    {
        if unique_key.is_valid() {
            if let Some(&r_idx) = self.unique_key_registers.get(&unique_key) {
                return r_idx;
            }
            let existing = find_existing_surface(false, proxy_handle);
            let reg = Register::new(proxy_handle, KeyWords::default(), unique_key.clone(), existing);
            let r_idx = self.registers.len();
            self.registers.push(reg);
            self.unique_key_registers.insert(unique_key, r_idx);
            return r_idx;
        }

        if scratch_key.is_valid() {
            if let Some(r_idx) = self.free_pool.find_and_remove(&scratch_key) {
                return r_idx;
            }
        }

        let existing = if scratch_key.is_valid() {
            if can_proxy_use_scratch(reuse_scratch_textures, is_render_target_proxy) {
                find_existing_surface(true, proxy_handle)
            } else {
                0
            }
        } else {
            // Unreachable in valid Ganesh usage unless unique_key was valid above,
            // kept safe without panicking.
            0
        };
        let reg = Register::new(proxy_handle, scratch_key, KeyWords::default(), existing);
        let r_idx = self.registers.len();
        self.registers.push(reg);
        r_idx
    }

    /// Exact port of `GrResourceAllocator::planAssignment`.
    pub fn plan_assignment<Q, L, R, E>(
        &mut self,
        reuse_scratch_textures: bool,
        mut query_proxy: Q,
        mut do_lazy_instantiate: L,
        mut query_recycle: R,
        mut find_existing_surface: E,
    ) -> bool
    where
        Q: FnMut(usize) -> PlanProxyQuery,
        L: FnMut(usize) -> bool,
        R: FnMut(usize, u32) -> (bool, bool),
        E: FnMut(bool, usize) -> usize,
    {
        self.intvl_hash.clear();

        while let Some(cur_idx) = self.intvl_list.pop_head(&mut self.intervals) {
            let start = self.intervals[cur_idx].start;
            let proxy_handle = self.intervals[cur_idx].proxy_handle;
            self.expire(start, reuse_scratch_textures, &mut query_recycle);
            self.active_intvls
                .insert_by_increasing_end(cur_idx, &mut self.intervals);

            let info = query_proxy(proxy_handle);
            if info.is_instantiated {
                continue;
            }
            if info.is_lazy {
                if info.is_fully_lazy && !do_lazy_instantiate(proxy_handle) {
                    self.record_failed_instantiation(info.is_promise_proxy);
                    break;
                }
                continue;
            }

            let r_idx = self.find_or_create_register(
                proxy_handle,
                info.is_render_target_proxy,
                info.unique_key,
                info.scratch_key,
                reuse_scratch_textures,
                &mut find_existing_surface,
            );
            self.intervals[cur_idx].register_idx = Some(r_idx);
        }

        self.expire(u32::MAX, reuse_scratch_textures, &mut query_recycle);
        !self.failed_instantiation
    }

    /// Exact port of `GrResourceAllocator::makeBudgetHeadroom` byte accounting.
    pub fn compute_budget_headroom<Q>(&mut self, mut query_budget: Q) -> usize
    where
        Q: FnMut(usize) -> BudgetProxyQuery,
    {
        let mut additional_bytes_needed: usize = 0;
        let mut cur = self.finished_intvls.peek_head();
        while let Some(idx) = cur {
            cur = self.intervals[idx].next;
            let proxy_handle = self.intervals[idx].proxy_handle;
            let reg_idx = self.intervals[idx].register_idx;
            let info = query_budget(proxy_handle);
            if !info.is_budgeted || info.is_instantiated {
                continue;
            }
            if info.is_lazy {
                additional_bytes_needed = additional_bytes_needed.saturating_add(info.gpu_memory_size);
            } else if let Some(r_idx) = reg_idx {
                let reg = &mut self.registers[r_idx];
                if !reg.accounted_for_in_budget && !reg.has_existing_surface() {
                    additional_bytes_needed =
                        additional_bytes_needed.saturating_add(info.gpu_memory_size);
                }
                reg.accounted_for_in_budget = true;
            }
        }
        additional_bytes_needed
    }

    /// Pops the next assignment step from `finished_intvls` for `GrResourceAllocator::assign`.
    pub fn pop_next_assign_step<F>(&mut self, mut query_state: F) -> Option<AssignStep>
    where
        F: FnMut(usize) -> (bool, bool), // proxy_handle -> (is_instantiated, is_lazy)
    {
        if self.failed_instantiation {
            return None;
        }
        let idx = self.finished_intvls.pop_head(&mut self.intervals)?;
        let proxy_handle = self.intervals[idx].proxy_handle;
        let (is_instantiated, is_lazy) = query_state(proxy_handle);
        if is_instantiated {
            return Some(AssignStep::SkipInstantiated);
        }
        if is_lazy {
            return Some(AssignStep::DoLazyInstantiation { proxy_handle });
        }
        let reg_idx = self.intervals[idx].register_idx?;
        let reg = &self.registers[reg_idx];
        Some(AssignStep::InstantiateRegister {
            proxy_handle,
            originating_proxy_handle: reg.originating_proxy_handle,
            existing_surface_handle: reg.existing_surface_handle,
            register_idx: reg_idx,
        })
    }

    /// Clears all internal state (preserving `failed_instantiation` flags, matching C++ `reset()`).
    pub fn reset(&mut self) {
        debug_assert!(self.active_intvls.empty());
        self.finished_intvls = IntervalList::default();
        self.intvl_list = IntervalList::default();
        self.intvl_hash.clear();
        self.unique_key_registers.clear();
        self.free_pool.clear();
        self.intervals.clear();
        self.registers.clear();
    }

    /// Clears all internal state AND failure flags so an allocator instance can be recycled
    /// across flushes while retaining heap capacities.
    pub fn hard_reset(&mut self) {
        self.active_intvls = IntervalList::default();
        self.reset();
        self.failed_instantiation = false;
        self.failed_non_promise_instantiation = false;
    }

    /// Helper for `Register` cleanup (returns all unique non-zero `existing_surface_handle`s held
    /// by registers before `reset` drops them).
    pub fn drain_existing_surface_handles(&mut self) -> Vec<usize> {
        let mut handles = Vec::new();
        for reg in &mut self.registers {
            if reg.existing_surface_handle != 0 {
                handles.push(reg.existing_surface_handle);
                reg.existing_surface_handle = 0;
            }
        }
        handles
    }

    pub fn interval_count(&self) -> usize {
        self.intervals.len()
    }

    pub fn register_count(&self) -> usize {
        self.registers.len()
    }

    pub fn free_pool_count(&self) -> usize {
        self.free_pool.count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(id: u32) -> KeyWords {
        KeyWords::from_raw(&[id, (1u32) | (1u32 << 16), id])
    }

    fn unique(id: u32) -> KeyWords {
        KeyWords::from_raw(&[id ^ 0x5555, (2u32) | (1u32 << 16), id])
    }

    #[test]
    fn keywords_inline_heap_and_borrow_slice_lookup() {
        let small = [0x1234_5678u32, 1 | (3 << 16), 10, 20, 30];
        let k_small = KeyWords::from_raw(&small);
        assert!(matches!(k_small, KeyWords::Inline { len: 5, .. }));
        assert_eq!(k_small.as_slice(), &small);

        let large = [0xdead_beefu32, 2 | (8 << 16), 1, 2, 3, 4, 5, 6, 7, 8];
        let k_large = KeyWords::from_raw(&large);
        assert!(matches!(k_large, KeyWords::Heap(_)));
        assert_eq!(k_large.as_slice(), &large);

        let mut map: FxHashMap<KeyWords, usize> = FxHashMap::default();
        map.insert(k_small, 111);
        map.insert(k_large, 222);
        // Zero-alloc lookup via `&[u32]`
        assert_eq!(map.get(small.as_slice()), Some(&111));
        assert_eq!(map.get(large.as_slice()), Some(&222));
    }

    #[test]
    fn interval_list_ordering_and_reuse() {
        let mut alloc = ResourceAllocator::new();
        // Proxy 1: [0, 2]
        assert_eq!(
            alloc.add_interval(1, 100, false, false, 0, 2, ActualUse::Yes, AllowRecycling::Yes),
            AddIntervalOutcome::Inserted
        );
        // Extend proxy 1 to [0, 3]
        assert_eq!(
            alloc.add_interval(1, 100, false, false, 2, 3, ActualUse::Yes, AllowRecycling::Yes),
            AddIntervalOutcome::Extended
        );
        // Proxy 2 overlaps proxy 1: [1, 4]
        assert_eq!(
            alloc.add_interval(2, 200, false, false, 1, 4, ActualUse::Yes, AllowRecycling::Yes),
            AddIntervalOutcome::Inserted
        );
        // Proxy 3 starts after proxy 1 ends: [4, 6] -> should reuse proxy 1's register!
        assert_eq!(
            alloc.add_interval(3, 300, false, false, 4, 6, ActualUse::Yes, AllowRecycling::Yes),
            AddIntervalOutcome::Inserted
        );

        let sk = scratch(42);
        let ok = alloc.plan_assignment(
            true,
            |_h| PlanProxyQuery {
                is_instantiated: false,
                is_lazy: false,
                is_fully_lazy: false,
                is_promise_proxy: false,
                is_render_target_proxy: true,
                unique_key: KeyWords::default(),
                scratch_key: sk.clone(),
            },
            |_| true,
            |_h, _uses| (true, false),
            |_by_scratch, _h| 0,
        );
        assert!(ok);
        // Proxy 1 and Proxy 2 overlapped -> 2 registers; Proxy 3 reused Proxy 1's register -> still 2!
        assert_eq!(alloc.register_count(), 2);

        // Headroom should count each of the 2 registers only ONCE (not 3 times!)
        let bytes = alloc.compute_budget_headroom(|_| BudgetProxyQuery {
            is_budgeted: true,
            is_instantiated: false,
            is_lazy: false,
            gpu_memory_size: 4096,
        });
        assert_eq!(bytes, 8192);
    }

    #[test]
    fn unique_key_deduplication_and_no_recycling() {
        let mut alloc = ResourceAllocator::new();
        let uk = unique(99);
        alloc.add_interval(1, 10, false, false, 0, 1, ActualUse::Yes, AllowRecycling::Yes);
        alloc.add_interval(2, 20, false, false, 2, 3, ActualUse::Yes, AllowRecycling::Yes);

        let ok = alloc.plan_assignment(
            true,
            |_| PlanProxyQuery {
                is_instantiated: false,
                is_lazy: false,
                is_fully_lazy: false,
                is_promise_proxy: false,
                is_render_target_proxy: false,
                unique_key: uk.clone(),
                scratch_key: KeyWords::default(),
            },
            |_| true,
            |_, _| (false, false),
            |_, _| 0,
        );
        assert!(ok);
        // Same unique key shares one register
        assert_eq!(alloc.register_count(), 1);
        assert_eq!(alloc.free_pool_count(), 0);
    }

    #[test]
    fn failed_promise_vs_non_promise() {
        let mut alloc = ResourceAllocator::new();
        alloc.record_failed_instantiation(true);
        assert!(alloc.failed_instantiation());
        assert!(alloc.failed_only_promise_instantiation());

        alloc.record_failed_instantiation(false);
        assert!(alloc.failed_instantiation());
        assert!(!alloc.failed_only_promise_instantiation());

        // reset() intentionally preserves failure flags
        alloc.reset();
        assert!(alloc.failed_instantiation());
        assert!(!alloc.failed_only_promise_instantiation());
    }

    #[test]
    fn disallow_recycling_prevents_reuse() {
        let mut alloc = ResourceAllocator::new();
        let sk = scratch(7);
        alloc.add_interval(1, 10, false, false, 0, 1, ActualUse::Yes, AllowRecycling::No);
        alloc.add_interval(2, 20, false, false, 5, 6, ActualUse::Yes, AllowRecycling::Yes);

        alloc.plan_assignment(
            true,
            |_| PlanProxyQuery {
                is_instantiated: false,
                is_lazy: false,
                is_fully_lazy: false,
                is_promise_proxy: false,
                is_render_target_proxy: true,
                unique_key: KeyWords::default(),
                scratch_key: sk.clone(),
            },
            |_| true,
            |_, _| (true, false),
            |_, _| 0,
        );
        // Recycling was disallowed on proxy 1, so proxy 2 needs a 2nd register.
        assert_eq!(alloc.register_count(), 2);
    }

    #[test]
    fn lazy_instantiated_and_assign_steps() {
        let mut alloc = ResourceAllocator::new();
        // Skipped & read-only outcomes
        assert_eq!(
            alloc.add_interval(1, 10, true, false, 0, 1, ActualUse::Yes, AllowRecycling::Yes),
            AddIntervalOutcome::Skipped
        );
        assert_eq!(
            alloc.add_interval(2, 20, false, true, 0, 1, ActualUse::Yes, AllowRecycling::Yes),
            AddIntervalOutcome::ReadOnly
        );
        // Normal deferred (proxy 3), partially lazy (proxy 4), fully lazy (proxy 5)
        alloc.add_interval(3, 30, false, false, 0, 2, ActualUse::Yes, AllowRecycling::Yes);
        alloc.add_interval(4, 40, false, false, 1, 3, ActualUse::Yes, AllowRecycling::Yes);
        alloc.add_interval(5, 50, false, false, 2, 4, ActualUse::Yes, AllowRecycling::Yes);

        let mut fully_lazy_instantiated = false;
        let sk = scratch(11);
        let ok = alloc.plan_assignment(
            true,
            |h| PlanProxyQuery {
                is_instantiated: false,
                is_lazy: h == 40 || h == 50,
                is_fully_lazy: h == 50,
                is_promise_proxy: false,
                is_render_target_proxy: false,
                unique_key: KeyWords::default(),
                scratch_key: sk.clone(),
            },
            |h| {
                assert_eq!(h, 50);
                fully_lazy_instantiated = true;
                true
            },
            |_, _| (false, false),
            |_by_scratch, _h| 999, // existing cached surface handle 999
        );
        assert!(ok);
        assert!(fully_lazy_instantiated);
        // Existing surface means headroom for proxy 3 is 0, only partially-lazy proxy 4 counts
        let headroom = alloc.compute_budget_headroom(|h| BudgetProxyQuery {
            is_budgeted: true,
            is_instantiated: h == 50,
            is_lazy: h == 40,
            gpu_memory_size: 1024,
        });
        assert_eq!(headroom, 1024);

        let s1 = alloc.pop_next_assign_step(|h| (h == 50, h == 40)).unwrap();
        assert_eq!(
            s1,
            AssignStep::InstantiateRegister {
                proxy_handle: 30,
                originating_proxy_handle: 30,
                existing_surface_handle: 999,
                register_idx: 0,
            }
        );
        let s2 = alloc.pop_next_assign_step(|h| (h == 50, h == 40)).unwrap();
        assert_eq!(s2, AssignStep::DoLazyInstantiation { proxy_handle: 40 });
        let s3 = alloc.pop_next_assign_step(|h| (h == 50, h == 40)).unwrap();
        assert_eq!(s3, AssignStep::SkipInstantiated);
        assert!(alloc.pop_next_assign_step(|_| (false, false)).is_none());

        assert_eq!(alloc.drain_existing_surface_handles(), vec![999]);
        alloc.reset();
        assert_eq!(alloc.interval_count(), 0);
        assert_eq!(alloc.register_count(), 0);
    }
}
