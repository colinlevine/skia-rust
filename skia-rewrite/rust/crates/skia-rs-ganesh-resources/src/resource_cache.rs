//! Safe Rust port of `src/gpu/ganesh/GrResourceCache.cpp` and `GrResourceCache.h`.
//!
//! Implements the GPU resource cache's core algorithms in 100% safe Rust:
//! - Indexed min-heap (`PurgeableHeap`, mirroring `SkTDPQueue`) ordered by LRU timestamp
//! - O(1) swap-remove non-purgeable tracking array
//! - Exact `u32` timestamp wraparound merge-compaction (`get_next_timestamp`)
//! - Budget accounting, high-water statistics, and exact `dumpStats` formatting
//! - `notifyARefCntReachedZero` lifecycle transition & scratch/budget promotion policy
//! - `purgeToMakeHeadroom`, `purgeUnlockedResources(time, opts)`, and
//!   `purgeUnlockedResources(bytesToPurge, preferScratch)` eviction planners.

use crate::resource_allocator::{FxHashMap, KeyWords};
use std::borrow::Borrow;

/// Default maximum budgeted resource bytes (256 MiB), matching `GrResourceCache::kDefaultMaxSize`.
pub const DEFAULT_MAX_RESOURCE_BYTES: usize = 256 * (1 << 20);

/// Mirror of `GrBudgetedType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BudgetedType {
    Budgeted = 0,
    UnbudgetedUncacheable = 1,
    UnbudgetedCacheable = 2,
}

impl BudgetedType {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Budgeted,
            2 => Self::UnbudgetedCacheable,
            _ => Self::UnbudgetedUncacheable,
        }
    }
}

/// Mirror of `GrGpuResource::LastRemovedRef`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LastRemovedRef {
    MainRef = 0,
    CommandBufferUsage = 1,
}

/// Mirror of `GrPurgeResourceOptions`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PurgeResourceOptions {
    AllResources = 0,
    ScratchResourcesOnly = 1,
}

/// Exact decision returned by `evaluate_zero_ref_policy` for `notifyARefCntReachedZero`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ZeroRefPurgeAction {
    /// Keep the purgeable resource in the cache as-is.
    Keep = 0,
    /// Promote an unbudgeted scratch-capable resource to budgeted and keep it.
    MakeBudgetedAndKeep = 1,
    /// Release the resource immediately.
    Release = 2,
}

/// Pure policy evaluation for lines 405-434 of `GrResourceCache.cpp`.
#[inline]
pub const fn evaluate_zero_ref_policy(
    budgeted_type: BudgetedType,
    has_unique_key: bool,
    has_scratch_key: bool,
    refs_wrapped_objects: bool,
    over_budget: bool,
    would_fit: bool,
) -> ZeroRefPurgeAction {
    match budgeted_type {
        BudgetedType::Budgeted => {
            let has_key = has_scratch_key || has_unique_key;
            if !over_budget && has_key {
                ZeroRefPurgeAction::Keep
            } else {
                ZeroRefPurgeAction::Release
            }
        }
        BudgetedType::UnbudgetedCacheable | BudgetedType::UnbudgetedUncacheable => {
            if has_unique_key && matches!(budgeted_type, BudgetedType::UnbudgetedCacheable) {
                return ZeroRefPurgeAction::Keep;
            }
            if !refs_wrapped_objects && has_scratch_key && would_fit {
                return ZeroRefPurgeAction::MakeBudgetedAndKeep;
            }
            ZeroRefPurgeAction::Release
        }
    }
}

/// Computes `GrResourceCache::purgeUnlockedResources(bytesToPurge, preferScratch)` target budget.
#[inline]
pub const fn compute_tmp_byte_budget(current_bytes: usize, bytes_to_purge: usize) -> usize {
    current_bytes.saturating_sub(bytes_to_purge)
}

/// Entry metadata tracked for a single cached GPU resource.
#[derive(Clone, Debug)]
pub struct CachedResourceEntry {
    pub handle: usize,
    pub gpu_memory_size: usize,
    pub budgeted_type: BudgetedType,
    pub refs_wrapped_objects: bool,
    pub has_unique_key: bool,
    pub has_scratch_key: bool,
    pub scratch_key: KeyWords,
    pub unique_key: KeyWords,
    pub timestamp: u32,
    pub time_became_purgeable_ns: i64,
    pub in_purgeable_queue: bool,
    pub array_index: usize,
}

/// Snapshot of cache statistics matching `GrResourceCache::Stats`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceCacheStats {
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

/// Exact port of `GrResourceCache::dumpStats` formatting (including `%d` and `%.2g%%` precision).
pub fn format_cache_stats(stats: &ResourceCacheStats) -> String {
    let byte_utilization = if stats.max_bytes == 0 {
        if stats.budgeted_bytes == 0 {
            f32::NAN
        } else {
            f32::INFINITY
        }
    } else {
        (100.0_f32 * (stats.budgeted_bytes as f32)) / (stats.max_bytes as f32)
    };
    let util_str = format_g2(byte_utilization);
    format!(
        "Budget: {} bytes\n\t\tEntry Count: current {} ({} budgeted, {} wrapped, {} locked, {} scratch), high {}\n\t\tEntry Bytes: current {} (budgeted {}, {}% full, {} unbudgeted) high {}\n",
        stats.max_bytes as i32,
        stats.total,
        stats.budgeted_count,
        stats.wrapped,
        stats.num_non_purgeable,
        stats.scratch,
        stats.high_water_count,
        stats.bytes as i32,
        stats.budgeted_bytes as i32,
        util_str,
        stats.unbudgeted_size as i32,
        stats.high_water_bytes as i32,
    )
}

/// Formats a float matching C `printf("%.2g", x)`.
pub fn format_g2(x: f32) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    if x.is_infinite() {
        return if x.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0".to_string()
        } else {
            "0".to_string()
        };
    }
    let abs = (x as f64).abs();
    let exp = abs.log10().floor() as i32;
    let sig_digits = 2i32;
    // Check rounding carry across power-of-10 boundary
    let scale = 10f64.powi(sig_digits - 1 - exp);
    let rounded = (abs * scale).round();
    let (eff_exp, eff_val) = if rounded >= 10f64.powi(sig_digits) {
        (exp + 1, abs)
    } else {
        (exp, abs)
    };
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if eff_exp < -4 || eff_exp >= sig_digits {
        let mantissa = eff_val / 10f64.powi(eff_exp);
        let s = format!("{:.1}", mantissa);
        let trimmed = trim_trailing_zeros(&s);
        let exp_sign = if eff_exp >= 0 { '+' } else { '-' };
        format!("{}{}e{}{:02}", sign, trimmed, exp_sign, eff_exp.abs())
    } else {
        let decimals = (sig_digits - 1 - eff_exp).max(0) as usize;
        let s = format!("{:.*}", decimals, eff_val);
        let trimmed = trim_trailing_zeros(&s);
        format!("{}{}", sign, trimmed)
    }
}

fn trim_trailing_zeros(s: &str) -> &str {
    if s.contains('.') {
        let s = s.trim_end_matches('0');
        s.trim_end_matches('.')
    } else {
        s
    }
}

/// Output item for timestamp compaction on `u32` wraparound (`getNextTimestamp`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TimestampReassign {
    pub handle: usize,
    pub new_timestamp: u32,
    pub new_index: usize,
    pub is_purgeable: bool,
}

/// Safe Rust indexed min-heap (`PurgeableHeap`) + budget/LRU manager mirroring `GrResourceCache`.
#[derive(Clone, Debug)]
pub struct ResourceCacheState {
    entries: FxHashMap<usize, CachedResourceEntry>,
    /// Min-heap of handles ordered by `entries[h].timestamp` ascending (oldest / LRU at index 0).
    purgeable_heap: Vec<usize>,
    /// Unordered array of non-purgeable handles with O(1) swap-remove.
    nonpurgeable: Vec<usize>,
    /// Scratch multi-map: `scratch_key -> Vec<handle>`.
    scratch_map: FxHashMap<KeyWords, Vec<usize>>,
    /// Unique map: `unique_key -> handle`.
    unique_map: FxHashMap<KeyWords, usize>,

    timestamp: u32,
    max_bytes: usize,
    bytes: usize,
    budgeted_count: i32,
    budgeted_bytes: usize,
    purgeable_bytes: usize,

    high_water_count: i32,
    high_water_bytes: usize,
    budgeted_high_water_count: i32,
    budgeted_high_water_bytes: usize,
}

impl Default for ResourceCacheState {
    fn default() -> Self {
        Self::new()
    }
}

impl ResourceCacheState {
    pub fn new() -> Self {
        Self {
            entries: FxHashMap::default(),
            purgeable_heap: Vec::new(),
            nonpurgeable: Vec::new(),
            scratch_map: FxHashMap::default(),
            unique_map: FxHashMap::default(),
            timestamp: 0,
            max_bytes: DEFAULT_MAX_RESOURCE_BYTES,
            bytes: 0,
            budgeted_count: 0,
            budgeted_bytes: 0,
            purgeable_bytes: 0,
            high_water_count: 0,
            high_water_bytes: 0,
            budgeted_high_water_count: 0,
            budgeted_high_water_bytes: 0,
        }
    }

    #[inline]
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    #[inline]
    pub fn set_limit(&mut self, bytes: usize) {
        self.max_bytes = bytes;
    }

    #[inline]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    #[inline]
    pub fn budgeted_bytes(&self) -> usize {
        self.budgeted_bytes
    }

    #[inline]
    pub fn budgeted_count(&self) -> i32 {
        self.budgeted_count
    }

    #[inline]
    pub fn purgeable_bytes(&self) -> usize {
        self.purgeable_bytes
    }

    #[inline]
    pub fn resource_count(&self) -> usize {
        self.purgeable_heap.len() + self.nonpurgeable.len()
    }

    #[inline]
    pub fn purgeable_count(&self) -> usize {
        self.purgeable_heap.len()
    }

    #[inline]
    pub fn nonpurgeable_count(&self) -> usize {
        self.nonpurgeable.len()
    }

    #[inline]
    pub fn over_budget(&self) -> bool {
        self.budgeted_bytes > self.max_bytes
    }

    #[inline]
    pub fn would_fit(&self, extra_bytes: usize) -> bool {
        self.budgeted_bytes
            .checked_add(extra_bytes)
            .map_or(false, |total| total <= self.max_bytes)
    }

    #[inline]
    pub fn change_timestamp(&mut self, new_ts: u32) {
        self.timestamp = new_ts;
    }

    #[inline]
    pub fn current_timestamp(&self) -> u32 {
        self.timestamp
    }

    #[inline]
    pub fn high_water_count(&self) -> i32 {
        self.high_water_count
    }

    #[inline]
    pub fn high_water_bytes(&self) -> usize {
        self.high_water_bytes
    }

    #[inline]
    pub fn budgeted_high_water_count(&self) -> i32 {
        self.budgeted_high_water_count
    }

    #[inline]
    pub fn budgeted_high_water_bytes(&self) -> usize {
        self.budgeted_high_water_bytes
    }

    /// Min-heap helpers preserving `entry.array_index`.
    fn heap_ts(&self, pos: usize) -> u32 {
        let h = self.purgeable_heap[pos];
        self.entries[&h].timestamp
    }

    fn heap_swap(&mut self, a: usize, b: usize) {
        self.purgeable_heap.swap(a, b);
        let ha = self.purgeable_heap[a];
        let hb = self.purgeable_heap[b];
        if let Some(ea) = self.entries.get_mut(&ha) {
            ea.array_index = a;
        }
        if let Some(eb) = self.entries.get_mut(&hb) {
            eb.array_index = b;
        }
    }

    fn heap_sift_up(&mut self, mut pos: usize) {
        while pos > 0 {
            let parent = (pos - 1) >> 1;
            if self.heap_ts(pos) < self.heap_ts(parent) {
                self.heap_swap(pos, parent);
                pos = parent;
            } else {
                break;
            }
        }
    }

    fn heap_sift_down(&mut self, mut pos: usize) {
        let len = self.purgeable_heap.len();
        loop {
            let left = (pos << 1) + 1;
            if left >= len {
                break;
            }
            let right = left + 1;
            let smallest = if right < len && self.heap_ts(right) < self.heap_ts(left) {
                right
            } else {
                left
            };
            if self.heap_ts(smallest) < self.heap_ts(pos) {
                self.heap_swap(pos, smallest);
                pos = smallest;
            } else {
                break;
            }
        }
    }

    fn heap_insert(&mut self, handle: usize) {
        let pos = self.purgeable_heap.len();
        self.purgeable_heap.push(handle);
        if let Some(e) = self.entries.get_mut(&handle) {
            e.array_index = pos;
            e.in_purgeable_queue = true;
        }
        self.heap_sift_up(pos);
    }

    fn heap_remove(&mut self, handle: usize) {
        let pos = match self.entries.get(&handle) {
            Some(e) if e.in_purgeable_queue => e.array_index,
            _ => return,
        };
        let last = self.purgeable_heap.len() - 1;
        if pos != last {
            self.heap_swap(pos, last);
        }
        self.purgeable_heap.pop();
        if let Some(e) = self.entries.get_mut(&handle) {
            e.in_purgeable_queue = false;
            e.array_index = usize::MAX;
        }
        if pos < self.purgeable_heap.len() {
            self.heap_sift_up(pos);
            self.heap_sift_down(pos);
        }
    }

    pub fn heap_peek(&self) -> Option<usize> {
        self.purgeable_heap.first().copied()
    }

    pub fn heap_sort(&mut self) {
        self.purgeable_heap
            .sort_by_key(|h| self.entries.get(h).map_or(u32::MAX, |e| e.timestamp));
        for (i, &h) in self.purgeable_heap.iter().enumerate() {
            if let Some(e) = self.entries.get_mut(&h) {
                e.array_index = i;
            }
        }
    }

    fn nonpurgeable_add(&mut self, handle: usize) {
        let idx = self.nonpurgeable.len();
        self.nonpurgeable.push(handle);
        if let Some(e) = self.entries.get_mut(&handle) {
            e.array_index = idx;
            e.in_purgeable_queue = false;
        }
    }

    fn nonpurgeable_remove(&mut self, handle: usize) {
        let idx = match self.entries.get(&handle) {
            Some(e) if !e.in_purgeable_queue => e.array_index,
            _ => return,
        };
        let tail = *self.nonpurgeable.last().expect("nonpurgeable not empty");
        self.nonpurgeable[idx] = tail;
        if let Some(te) = self.entries.get_mut(&tail) {
            te.array_index = idx;
        }
        self.nonpurgeable.pop();
        if let Some(e) = self.entries.get_mut(&handle) {
            e.array_index = usize::MAX;
        }
    }

    /// Exact port of `GrResourceCache::getNextTimestamp()`, including O(n log n) wraparound
    /// timestamp merge-compaction when `self.timestamp == 0` and resources exist!
    pub fn get_next_timestamp(&mut self) -> (u32, Vec<TimestampReassign>) {
        let mut reassignments = Vec::new();
        if self.timestamp == 0 {
            let count = self.resource_count();
            if count > 0 {
                // Sort purgeable and nonpurgeable by existing timestamp
                let mut sorted_p: Vec<(u32, usize)> = self
                    .purgeable_heap
                    .iter()
                    .map(|&h| (self.entries[&h].timestamp, h))
                    .collect();
                sorted_p.sort_by_key(|&(ts, _)| ts);

                self.nonpurgeable
                    .sort_by_key(|h| self.entries[h].timestamp);

                let mut curr_p = 0usize;
                let mut curr_np = 0usize;
                while curr_p < sorted_p.len() && curr_np < self.nonpurgeable.len() {
                    let ts_p = sorted_p[curr_p].0;
                    let np_h = self.nonpurgeable[curr_np];
                    let ts_np = self.entries[&np_h].timestamp;
                    if ts_p < ts_np {
                        let p_h = sorted_p[curr_p].1;
                        let new_ts = self.timestamp;
                        self.timestamp = self.timestamp.wrapping_add(1);
                        if let Some(e) = self.entries.get_mut(&p_h) {
                            e.timestamp = new_ts;
                        }
                        reassignments.push(TimestampReassign {
                            handle: p_h,
                            new_timestamp: new_ts,
                            new_index: curr_p,
                            is_purgeable: true,
                        });
                        curr_p += 1;
                    } else {
                        let new_ts = self.timestamp;
                        self.timestamp = self.timestamp.wrapping_add(1);
                        if let Some(e) = self.entries.get_mut(&np_h) {
                            e.timestamp = new_ts;
                            e.array_index = curr_np;
                        }
                        reassignments.push(TimestampReassign {
                            handle: np_h,
                            new_timestamp: new_ts,
                            new_index: curr_np,
                            is_purgeable: false,
                        });
                        curr_np += 1;
                    }
                }

                while curr_p < sorted_p.len() {
                    let p_h = sorted_p[curr_p].1;
                    let new_ts = self.timestamp;
                    self.timestamp = self.timestamp.wrapping_add(1);
                    if let Some(e) = self.entries.get_mut(&p_h) {
                        e.timestamp = new_ts;
                    }
                    reassignments.push(TimestampReassign {
                        handle: p_h,
                        new_timestamp: new_ts,
                        new_index: curr_p,
                        is_purgeable: true,
                    });
                    curr_p += 1;
                }

                while curr_np < self.nonpurgeable.len() {
                    let np_h = self.nonpurgeable[curr_np];
                    let new_ts = self.timestamp;
                    self.timestamp = self.timestamp.wrapping_add(1);
                    if let Some(e) = self.entries.get_mut(&np_h) {
                        e.timestamp = new_ts;
                        e.array_index = curr_np;
                    }
                    reassignments.push(TimestampReassign {
                        handle: np_h,
                        new_timestamp: new_ts,
                        new_index: curr_np,
                        is_purgeable: false,
                    });
                    curr_np += 1;
                }

                // Rebuild purgeable heap in sorted timestamp order (already a valid min-heap!)
                self.purgeable_heap.clear();
                for (i, &(_, p_h)) in sorted_p.iter().enumerate() {
                    self.purgeable_heap.push(p_h);
                    if let Some(e) = self.entries.get_mut(&p_h) {
                        e.array_index = i;
                        e.in_purgeable_queue = true;
                    }
                }
            }
        }
        let ts = self.timestamp;
        self.timestamp = self.timestamp.wrapping_add(1);
        (ts, reassignments)
    }

    /// Inserts a newly created (non-purgeable) resource into the cache.
    pub fn insert_resource(
        &mut self,
        handle: usize,
        gpu_memory_size: usize,
        budgeted_type: BudgetedType,
        refs_wrapped_objects: bool,
        scratch_key: KeyWords,
    ) -> (u32, Vec<TimestampReassign>) {
        let (ts, reassignments) = self.get_next_timestamp();
        let entry = CachedResourceEntry {
            handle,
            gpu_memory_size,
            budgeted_type,
            refs_wrapped_objects,
            has_unique_key: false,
            has_scratch_key: scratch_key.is_valid(),
            scratch_key,
            unique_key: KeyWords::default(),
            timestamp: ts,
            time_became_purgeable_ns: 0,
            in_purgeable_queue: false,
            array_index: usize::MAX,
        };
        self.entries.insert(handle, entry);
        self.nonpurgeable_add(handle);

        self.bytes = self.bytes.saturating_add(gpu_memory_size);
        let count = self.resource_count() as i32;
        if count > self.high_water_count {
            self.high_water_count = count;
        }
        if self.bytes > self.high_water_bytes {
            self.high_water_bytes = self.bytes;
        }

        if budgeted_type == BudgetedType::Budgeted {
            self.budgeted_count += 1;
            self.budgeted_bytes = self.budgeted_bytes.saturating_add(gpu_memory_size);
            if self.budgeted_count > self.budgeted_high_water_count {
                self.budgeted_high_water_count = self.budgeted_count;
            }
            if self.budgeted_bytes > self.budgeted_high_water_bytes {
                self.budgeted_high_water_bytes = self.budgeted_bytes;
            }
        }

        (ts, reassignments)
    }

    /// Removes a resource from the cache and updates all byte/count/map invariants.
    pub fn remove_resource(&mut self, handle: usize) {
        let in_purgeable_queue = match self.entries.get(&handle) {
            Some(e) => e.in_purgeable_queue,
            None => return,
        };
        if in_purgeable_queue {
            self.heap_remove(handle);
        } else {
            self.nonpurgeable_remove(handle);
        }
        let Some(entry) = self.entries.remove(&handle) else {
            return;
        };
        if in_purgeable_queue {
            self.purgeable_bytes = self.purgeable_bytes.saturating_sub(entry.gpu_memory_size);
        }
        self.bytes = self.bytes.saturating_sub(entry.gpu_memory_size);
        if entry.budgeted_type == BudgetedType::Budgeted {
            self.budgeted_count -= 1;
            self.budgeted_bytes = self.budgeted_bytes.saturating_sub(entry.gpu_memory_size);
        }
        if entry.has_scratch_key {
            self.scratch_remove(&entry.scratch_key, handle);
        }
        if entry.has_unique_key {
            if self.unique_map.get(&entry.unique_key) == Some(&handle) {
                self.unique_map.remove(&entry.unique_key);
            }
        }
    }

    pub fn scratch_insert(&mut self, key: KeyWords, handle: usize) {
        if key.is_valid() {
            self.scratch_map.entry(key).or_default().push(handle);
        }
    }

    pub fn scratch_remove<K: Borrow<[u32]> + ?Sized>(&mut self, key: &K, handle: usize) {
        let key_slice = key.borrow();
        if let Some(vec) = self.scratch_map.get_mut(key_slice) {
            if let Some(pos) = vec.iter().rposition(|&h| h == handle) {
                vec.swap_remove(pos);
            }
            if vec.is_empty() {
                self.scratch_map.remove(key_slice);
            }
        }
    }

    pub fn scratch_find_and_remove<K: Borrow<[u32]> + ?Sized>(&mut self, key: &K) -> Option<usize> {
        let key_slice = key.borrow();
        let vec = self.scratch_map.get_mut(key_slice)?;
        let handle = vec.pop();
        if vec.is_empty() {
            self.scratch_map.remove(key_slice);
        }
        handle
    }

    pub fn set_unique_key(&mut self, handle: usize, new_key: KeyWords) {
        if let Some(e) = self.entries.get_mut(&handle) {
            if e.has_unique_key {
                if self.unique_map.get(&e.unique_key) == Some(&handle) {
                    self.unique_map.remove(&e.unique_key);
                }
            }
            e.has_unique_key = new_key.is_valid();
            e.unique_key = new_key.clone();
            if new_key.is_valid() {
                self.unique_map.insert(new_key, handle);
            }
        }
    }

    pub fn remove_unique_key(&mut self, handle: usize) {
        if let Some(e) = self.entries.get_mut(&handle) {
            if e.has_unique_key {
                if self.unique_map.get(&e.unique_key) == Some(&handle) {
                    self.unique_map.remove(&e.unique_key);
                }
                e.has_unique_key = false;
                e.unique_key = KeyWords::default();
            }
        }
    }

    pub fn remove_scratch_key(&mut self, handle: usize) {
        if let Some(e) = self.entries.get_mut(&handle) {
            let old = std::mem::take(&mut e.scratch_key);
            e.has_scratch_key = false;
            if old.is_valid() {
                self.scratch_remove(&old, handle);
            }
        }
    }

    /// Transitions a resource to non-purgeable (if purgeable) and bumps its MRU timestamp.
    pub fn make_resource_mru(&mut self, handle: usize) -> (u32, Vec<TimestampReassign>) {
        if let Some((true, size)) = self
            .entries
            .get(&handle)
            .map(|e| (e.in_purgeable_queue, e.gpu_memory_size))
        {
            self.purgeable_bytes = self.purgeable_bytes.saturating_sub(size);
            self.heap_remove(handle);
            self.nonpurgeable_add(handle);
        }
        let (ts, reassignments) = self.get_next_timestamp();
        if let Some(e) = self.entries.get_mut(&handle) {
            e.timestamp = ts;
        }
        (ts, reassignments)
    }

    /// Moves a resource from non-purgeable to the purgeable min-heap, assigns its timestamp and
    /// purgeable time, and evaluates whether to keep, promote to budgeted, or release immediately.
    pub fn mark_purgeable_and_evaluate(
        &mut self,
        handle: usize,
        now_ns: i64,
    ) -> (u32, Vec<TimestampReassign>, ZeroRefPurgeAction) {
        let (ts, reassignments) = self.get_next_timestamp();
        if let Some(e) = self.entries.get_mut(&handle) {
            e.timestamp = ts;
            e.time_became_purgeable_ns = now_ns;
        }
        self.nonpurgeable_remove(handle);
        self.heap_insert(handle);

        let (size, btype, has_uk, has_sk, wrapped) = match self.entries.get(&handle) {
            Some(e) => (
                e.gpu_memory_size,
                e.budgeted_type,
                e.has_unique_key,
                e.has_scratch_key,
                e.refs_wrapped_objects,
            ),
            None => return (ts, reassignments, ZeroRefPurgeAction::Release),
        };
        self.purgeable_bytes = self.purgeable_bytes.saturating_add(size);

        let action = evaluate_zero_ref_policy(
            btype,
            has_uk,
            has_sk,
            wrapped,
            self.over_budget(),
            self.would_fit(size),
        );
        (ts, reassignments, action)
    }

    /// Updates budget accounting when a resource transitions between budgeted and unbudgeted.
    pub fn did_change_budget_status(&mut self, handle: usize, new_budgeted_type: BudgetedType) {
        let size = match self.entries.get_mut(&handle) {
            Some(e) => {
                e.budgeted_type = new_budgeted_type;
                e.gpu_memory_size
            }
            None => return,
        };
        if new_budgeted_type == BudgetedType::Budgeted {
            self.budgeted_count += 1;
            self.budgeted_bytes = self.budgeted_bytes.saturating_add(size);
            if self.budgeted_bytes > self.budgeted_high_water_bytes {
                self.budgeted_high_water_bytes = self.budgeted_bytes;
            }
            if self.budgeted_count > self.budgeted_high_water_count {
                self.budgeted_high_water_count = self.budgeted_count;
            }
        } else {
            self.budgeted_count -= 1;
            self.budgeted_bytes = self.budgeted_bytes.saturating_sub(size);
        }
    }

    /// Exact port of `GrResourceCache::purgeToMakeHeadroom` selection algorithm!
    /// Returns `Some(handles_to_release)` if enough headroom can be made (empty vec if already fits),
    /// or `None` if it is impossible to make the requested headroom.
    pub fn plan_purge_to_make_headroom(
        &mut self,
        desired_headroom_bytes: usize,
    ) -> Option<Vec<usize>> {
        if desired_headroom_bytes > self.max_bytes {
            return None;
        }
        if self.would_fit(desired_headroom_bytes) {
            return Some(Vec::new());
        }
        self.heap_sort();

        let mut projected_budget = self.budgeted_bytes;
        let mut purge_cnt = 0usize;
        for (i, &h) in self.purgeable_heap.iter().enumerate() {
            if let Some(e) = self.entries.get(&h) {
                if e.budgeted_type == BudgetedType::Budgeted {
                    projected_budget = projected_budget.saturating_sub(e.gpu_memory_size);
                }
            }
            if projected_budget
                .checked_add(desired_headroom_bytes)
                .map_or(false, |t| t <= self.max_bytes)
            {
                purge_cnt = i + 1;
                break;
            }
        }
        if purge_cnt == 0 {
            return None;
        }
        Some(self.purgeable_heap[..purge_cnt].to_vec())
    }

    /// Plans which scratch resources to purge for `purgeUnlockedResources(purgeTime, kScratchResourcesOnly)`.
    pub fn plan_purge_scratch_unlocked(&mut self, purge_time_ns: Option<i64>) -> Vec<usize> {
        if let Some(pt) = purge_time_ns {
            if let Some(top) = self.heap_peek() {
                if self.entries[&top].time_became_purgeable_ns >= pt {
                    return Vec::new();
                }
            }
        }
        self.heap_sort();
        let mut out = Vec::new();
        for &h in &self.purgeable_heap {
            let e = &self.entries[&h];
            if let Some(pt) = purge_time_ns {
                if e.time_became_purgeable_ns >= pt {
                    break;
                }
            }
            if !e.has_unique_key {
                out.push(h);
            }
        }
        out
    }

    /// Plans which scratch resources to purge first for `purgeUnlockedResources(bytesToPurge, true)`.
    pub fn plan_purge_scratch_bytes(&mut self, bytes_to_purge: usize) -> Vec<usize> {
        let tmp_byte_budget = compute_tmp_byte_budget(self.bytes, bytes_to_purge);
        let mut still_over = tmp_byte_budget < self.bytes;
        if bytes_to_purge >= self.purgeable_bytes || !still_over {
            return Vec::new();
        }
        self.heap_sort();
        let mut out = Vec::new();
        let mut scratch_byte_count = 0usize;
        for &h in &self.purgeable_heap {
            if !still_over {
                break;
            }
            let e = &self.entries[&h];
            if !e.has_unique_key {
                out.push(h);
                scratch_byte_count = scratch_byte_count.saturating_add(e.gpu_memory_size);
                still_over = tmp_byte_budget < self.bytes.saturating_sub(scratch_byte_count);
            }
        }
        out
    }

    /// Computes full `ResourceCacheStats` snapshot.
    pub fn compute_stats(&self) -> ResourceCacheStats {
        let mut stats = ResourceCacheStats {
            total: self.resource_count() as i32,
            num_purgeable: self.purgeable_heap.len() as i32,
            num_non_purgeable: self.nonpurgeable.len() as i32,
            bytes: self.bytes,
            budgeted_count: self.budgeted_count,
            budgeted_bytes: self.budgeted_bytes,
            purgeable_bytes: self.purgeable_bytes,
            max_bytes: self.max_bytes,
            high_water_count: self.high_water_count,
            high_water_bytes: self.high_water_bytes,
            budgeted_high_water_count: self.budgeted_high_water_count,
            budgeted_high_water_bytes: self.budgeted_high_water_bytes,
            ..Default::default()
        };
        for e in self.entries.values() {
            if !e.has_unique_key && e.has_scratch_key && e.budgeted_type == BudgetedType::Budgeted {
                stats.scratch += 1;
            }
            if e.refs_wrapped_objects {
                stats.wrapped += 1;
            }
            if e.budgeted_type != BudgetedType::Budgeted {
                stats.unbudgeted_size += e.gpu_memory_size;
            }
        }
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sk(n: u32) -> KeyWords {
        KeyWords::from_raw(&[n, 1 | (1 << 16), n])
    }

    #[test]
    fn budget_and_headroom_purge() {
        let mut cache = ResourceCacheState::new();
        cache.set_limit(1024);

        cache.insert_resource(1, 400, BudgetedType::Budgeted, false, sk(1));
        cache.insert_resource(2, 400, BudgetedType::Budgeted, false, sk(2));
        cache.insert_resource(3, 200, BudgetedType::Budgeted, false, sk(3));
        assert!(!cache.over_budget());
        assert_eq!(cache.budgeted_bytes(), 1000);

        // Make 1 and 2 purgeable (ts order: 1 older than 2)
        let (_, _, a1) = cache.mark_purgeable_and_evaluate(1, 100);
        let (_, _, a2) = cache.mark_purgeable_and_evaluate(2, 200);
        assert_eq!(a1, ZeroRefPurgeAction::Keep);
        assert_eq!(a2, ZeroRefPurgeAction::Keep);
        assert_eq!(cache.purgeable_bytes(), 800);

        // Need 500 bytes headroom -> 1000 + 500 > 1024; purging 1 (400) gives 600 + 500 = 1100 > 1024;
        // purging 1 and 2 gives 200 + 500 = 700 <= 1024!
        let plan = cache.plan_purge_to_make_headroom(500).unwrap();
        assert_eq!(plan, vec![1, 2]);

        // Need 900 bytes -> impossible because resource 3 (200 bytes) is non-purgeable (200+900>1024)
        assert!(cache.plan_purge_to_make_headroom(900).is_none());
    }

    #[test]
    fn timestamp_wraparound_compaction() {
        let mut cache = ResourceCacheState::new();
        cache.change_timestamp(u32::MAX - 1);
        let (ts1, r1) = cache.insert_resource(10, 100, BudgetedType::Budgeted, false, sk(1));
        assert_eq!(ts1, u32::MAX - 1);
        assert!(r1.is_empty());

        let (ts2, r2) = cache.insert_resource(20, 100, BudgetedType::Budgeted, false, sk(2));
        assert_eq!(ts2, u32::MAX);
        assert!(r2.is_empty());

        // Next timestamp sees timestamp == 0 with 2 existing resources -> compacts them to 0, 1 and returns 2!
        let (ts3, r3) = cache.insert_resource(30, 100, BudgetedType::Budgeted, false, sk(3));
        assert_eq!(ts3, 2);
        assert_eq!(r3.len(), 2);
        assert_eq!(r3[0].handle, 10);
        assert_eq!(r3[0].new_timestamp, 0);
        assert_eq!(r3[1].handle, 20);
        assert_eq!(r3[1].new_timestamp, 1);
    }

    #[test]
    fn zero_ref_policy_variants() {
        // Budgeted, under budget, has key -> Keep
        assert_eq!(
            evaluate_zero_ref_policy(BudgetedType::Budgeted, false, true, false, false, true),
            ZeroRefPurgeAction::Keep
        );
        // Budgeted, over budget -> Release
        assert_eq!(
            evaluate_zero_ref_policy(BudgetedType::Budgeted, false, true, false, true, false),
            ZeroRefPurgeAction::Release
        );
        // Budgeted, no keys -> Release
        assert_eq!(
            evaluate_zero_ref_policy(BudgetedType::Budgeted, false, false, false, false, true),
            ZeroRefPurgeAction::Release
        );
        // UnbudgetedCacheable with unique key -> Keep
        assert_eq!(
            evaluate_zero_ref_policy(
                BudgetedType::UnbudgetedCacheable,
                true,
                false,
                true,
                true,
                false
            ),
            ZeroRefPurgeAction::Keep
        );
        // Unbudgeted non-wrapped with scratch key that fits -> MakeBudgetedAndKeep
        assert_eq!(
            evaluate_zero_ref_policy(
                BudgetedType::UnbudgetedUncacheable,
                false,
                true,
                false,
                false,
                true
            ),
            ZeroRefPurgeAction::MakeBudgetedAndKeep
        );
    }

    #[test]
    fn format_stats_exact() {
        let stats = ResourceCacheStats {
            total: 5,
            num_purgeable: 2,
            num_non_purgeable: 3,
            scratch: 1,
            wrapped: 0,
            unbudgeted_size: 128,
            bytes: 1024,
            budgeted_count: 4,
            budgeted_bytes: 896,
            purgeable_bytes: 256,
            max_bytes: 4096,
            high_water_count: 6,
            high_water_bytes: 2048,
            budgeted_high_water_count: 5,
            budgeted_high_water_bytes: 1024,
        };
        let s = format_cache_stats(&stats);
        assert!(s.contains("Budget: 4096 bytes\n"));
        assert!(s.contains("Entry Count: current 5 (4 budgeted, 0 wrapped, 3 locked, 1 scratch), high 6\n"));
        assert!(s.contains("Entry Bytes: current 1024 (budgeted 896, 22% full, 128 unbudgeted) high 2048\n"));
    }

    #[test]
    fn scratch_time_and_byte_purge_planners() {
        let mut cache = ResourceCacheState::new();
        cache.set_limit(10_000);
        // Resource 1: scratch, size 300, purgeable at t=100
        // Resource 2: unique-keyed, size 400, purgeable at t=200
        // Resource 3: scratch, size 500, purgeable at t=300
        cache.insert_resource(1, 300, BudgetedType::Budgeted, false, sk(1));
        cache.insert_resource(2, 400, BudgetedType::Budgeted, false, sk(2));
        cache.insert_resource(3, 500, BudgetedType::Budgeted, false, sk(3));
        cache.set_unique_key(2, KeyWords::from_raw(&[99, 2 | (1 << 16), 99]));

        cache.mark_purgeable_and_evaluate(1, 100);
        cache.mark_purgeable_and_evaluate(2, 200);
        cache.mark_purgeable_and_evaluate(3, 300);

        // Scratch unlocked older than t=250 -> only resource 1
        assert_eq!(cache.plan_purge_scratch_unlocked(Some(250)), vec![1]);
        // All scratch unlocked -> resources 1 and 3 (skips uniquely keyed 2)
        assert_eq!(cache.plan_purge_scratch_unlocked(None), vec![1, 3]);
        // Scratch bytes purge for 400 bytes (< purgeable_bytes 1200) -> 1 (300) + 3 (500) = 800 >= 400
        assert_eq!(cache.plan_purge_scratch_bytes(400), vec![1, 3]);
        // Scratch bytes purge for 200 bytes -> resource 1 (300) alone suffices!
        assert_eq!(cache.plan_purge_scratch_bytes(200), vec![1]);

        // Make resource 1 MRU -> removed from purgeable heap, purgeable bytes drops by 300
        cache.make_resource_mru(1);
        assert_eq!(cache.purgeable_bytes(), 900);
        assert_eq!(cache.nonpurgeable_count(), 1);
        assert_eq!(cache.purgeable_count(), 2);

        // Budget status change on resource 1 (unbudgeted)
        cache.did_change_budget_status(1, BudgetedType::UnbudgetedUncacheable);
        assert_eq!(cache.budgeted_count(), 2);
        assert_eq!(cache.budgeted_bytes(), 900);

        // Remove resource 3
        cache.remove_resource(3);
        assert_eq!(cache.resource_count(), 2);
        assert_eq!(cache.bytes(), 700);
        assert_eq!(cache.purgeable_bytes(), 400);
    }
}
