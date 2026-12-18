//! CPU & GPU descriptor heap ID generation, handle math, free-list allocation,
//! bump-allocated shader-visible descriptor table pools, and view descriptor builders.
//!
//! Covers: `GrD3DDescriptorHeap.cpp`, `GrD3DCpuDescriptorManager.cpp`,
//! `GrD3DDescriptorTableManager.cpp`.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::types::{
    D3D12_COMPARISON_FUNC_ALWAYS, D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
    D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_SRV_DIMENSION_TEXTURE2D,
    D3D12_TEXTURE_ADDRESS_MODE_CLAMP, D3D12_UAV_DIMENSION_TEXTURE2D,
};

pub const CPU_POOL_INITIAL_DESCRIPTORS: u32 = 32;
pub const GPU_TABLE_POOL_INITIAL_DESCRIPTORS: u32 = 256;
pub const GPU_TABLE_POOL_MAX_DESCRIPTORS: u32 = 2048;

// ============================================================================
// Descriptor heap ID generator & handle arithmetic (`GrD3DDescriptorHeap.cpp`)
// ============================================================================

static NEXT_DESCRIPTOR_HEAP_ID: AtomicU32 = AtomicU32::new(1);

/// Generates a globally unique non-zero descriptor heap ID (`GrD3DDescriptorHeapGenID`).
pub fn next_descriptor_heap_unique_id() -> u32 {
    loop {
        let id = NEXT_DESCRIPTOR_HEAP_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

/// Computes `D3D12_CPU_DESCRIPTOR_HANDLE::ptr` for `index`.
pub const fn cpu_handle_ptr(heap_start: usize, index: u32, increment_size: usize) -> usize {
    heap_start.wrapping_add((index as usize).wrapping_mul(increment_size))
}

/// Computes `D3D12_GPU_DESCRIPTOR_HANDLE::ptr` for `index`.
pub const fn gpu_handle_ptr(heap_start: u64, index: u32, increment_size: usize) -> u64 {
    heap_start.wrapping_add((index as u64).wrapping_mul(increment_size as u64))
}

/// Recovers the descriptor index from a CPU handle pointer, validating bounds and alignment.
pub const fn index_from_cpu_ptr(
    heap_start: usize,
    handle_ptr: usize,
    increment_size: usize,
    num_descriptors: u32,
) -> Option<u32> {
    if increment_size == 0 || handle_ptr < heap_start {
        return None;
    }
    let delta = handle_ptr - heap_start;
    if delta % increment_size != 0 {
        return None;
    }
    let index = delta / increment_size;
    if index >= num_descriptors as usize {
        return None;
    }
    Some(index as u32)
}

// ============================================================================
// View descriptor builders (`GrD3DCpuDescriptorManager.cpp`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CbvDesc {
    pub buffer_location: u64,
    pub size_in_bytes: u32,
}

pub const fn build_cbv_desc(buffer_gpu_va: u64, offset: usize, size: usize) -> CbvDesc {
    CbvDesc {
        buffer_location: buffer_gpu_va.wrapping_add(offset as u64),
        size_in_bytes: size as u32,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SrvTexture2dDesc {
    pub format: u32,
    pub view_dimension: u32,
    pub most_detailed_mip: u32,
    pub mip_levels: u32,
    pub shader_4_component_mapping: u32,
}

pub const fn build_srv_texture2d_desc(
    format: u32,
    most_detailed_mip: u32,
    mip_levels: u32,
) -> SrvTexture2dDesc {
    SrvTexture2dDesc {
        format,
        view_dimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        most_detailed_mip,
        mip_levels,
        shader_4_component_mapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UavDescPlan {
    pub use_null_desc: bool,
    pub format: u32,
    pub view_dimension: u32,
    pub mip_slice: u32,
}

pub const fn build_uav_desc_plan(dimension: u32, format: u32, mip_slice: u32) -> UavDescPlan {
    if dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        UavDescPlan {
            use_null_desc: true,
            format: 0,
            view_dimension: 0,
            mip_slice: 0,
        }
    } else {
        UavDescPlan {
            use_null_desc: false,
            format,
            view_dimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            mip_slice,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SamplerDesc {
    pub filter: u32,
    pub address_u: u32,
    pub address_v: u32,
    pub address_w: u32,
    pub mip_lod_bias: f32,
    pub max_anisotropy: u32,
    pub comparison_func: u32,
    pub border_color: [f32; 4],
    pub min_lod: f32,
    pub max_lod: f32,
}

pub const fn build_sampler_desc(
    filter: u32,
    max_lod: f32,
    max_anisotropy: u32,
    address_u: u32,
    address_v: u32,
) -> SamplerDesc {
    SamplerDesc {
        filter,
        address_u,
        address_v,
        address_w: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        mip_lod_bias: 0.0,
        max_anisotropy,
        comparison_func: D3D12_COMPARISON_FUNC_ALWAYS,
        border_color: [0.0, 0.0, 0.0, 0.0],
        min_lod: 0.0,
        max_lod,
    }
}

// ============================================================================
// CPU Descriptor Heap free-list & Pool state (`GrD3DCpuDescriptorManager.cpp`)
// ============================================================================

/// Allocated CPU descriptor slot returned by `CpuDescriptorHeapFreeList`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuHandleSlot {
    pub index: u32,
    pub cpu_ptr: usize,
    pub heap_id: u32,
}

/// Bitset-backed free-list allocator for a single CPU-only descriptor heap.
#[derive(Debug, Clone)]
pub struct CpuDescriptorHeapFreeList {
    heap_id: u32,
    cpu_start: usize,
    increment_size: usize,
    num_descriptors: u32,
    free_count: u32,
    free_words: Vec<u64>,
}

impl CpuDescriptorHeapFreeList {
    pub fn new(heap_id: u32, cpu_start: usize, increment_size: usize, num_descriptors: u32) -> Self {
        let word_count = (num_descriptors as usize).div_ceil(64);
        let mut free_words = vec![u64::MAX; word_count];
        let rem = (num_descriptors as usize) % 64;
        if rem != 0 {
            if let Some(last) = free_words.last_mut() {
                *last = (1u64 << rem) - 1;
            }
        }
        Self {
            heap_id,
            cpu_start,
            increment_size,
            num_descriptors,
            free_count: num_descriptors,
            free_words,
        }
    }

    pub const fn heap_id(&self) -> u32 {
        self.heap_id
    }

    pub const fn num_descriptors(&self) -> u32 {
        self.num_descriptors
    }

    pub const fn free_count(&self) -> u32 {
        self.free_count
    }

    pub const fn can_allocate(&self) -> bool {
        self.free_count > 0
    }

    pub const fn owns_handle(&self, heap_id: u32) -> bool {
        self.heap_id == heap_id
    }

    /// Allocates the lowest-indexed free descriptor slot.
    pub fn allocate(&mut self) -> Option<CpuHandleSlot> {
        if self.free_count == 0 {
            return None;
        }
        for (word_idx, word) in self.free_words.iter_mut().enumerate() {
            if *word != 0 {
                let bit = word.trailing_zeros();
                let index = (word_idx as u32) * 64 + bit;
                if index < self.num_descriptors {
                    *word &= !(1u64 << bit);
                    self.free_count -= 1;
                    return Some(CpuHandleSlot {
                        index,
                        cpu_ptr: cpu_handle_ptr(self.cpu_start, index, self.increment_size),
                        heap_id: self.heap_id,
                    });
                }
            }
        }
        None
    }

    /// Frees a descriptor slot by index. Returns `true` if freed (was allocated).
    pub fn free_index(&mut self, index: u32) -> bool {
        if index >= self.num_descriptors {
            return false;
        }
        let word_idx = (index / 64) as usize;
        let mask = 1u64 << (index % 64);
        if (self.free_words[word_idx] & mask) != 0 {
            return false; // Already free
        }
        self.free_words[word_idx] |= mask;
        self.free_count += 1;
        true
    }

    /// Frees a descriptor slot by `(cpu_ptr, heap_id)`.
    pub fn free_handle(&mut self, cpu_ptr: usize, heap_id: u32) -> bool {
        if !self.owns_handle(heap_id) {
            return false;
        }
        let Some(index) = index_from_cpu_ptr(
            self.cpu_start,
            cpu_ptr,
            self.increment_size,
            self.num_descriptors,
        ) else {
            return false;
        };
        self.free_index(index)
    }
}

/// Action returned by `CpuDescriptorPoolState::try_allocate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuPoolAllocResult {
    Allocated(CpuHandleSlot),
    NeedNewHeap { num_descriptors: u32 },
}

/// Growth policy helper for `GrD3DCpuDescriptorManager::HeapPool`:
/// returns `(descriptors_to_allocate, next_max_available_descriptors)`.
pub const fn cpu_pool_next_growth(current_max_available: u32) -> (u32, u32) {
    (current_max_available, current_max_available.saturating_mul(2))
}

/// Stateful CPU descriptor heap pool managing multiple `CpuDescriptorHeapFreeList` heaps.
#[derive(Debug, Clone)]
pub struct CpuDescriptorPoolState {
    heap_type: u32,
    max_available_descriptors: u32,
    heaps: Vec<CpuDescriptorHeapFreeList>,
}

impl CpuDescriptorPoolState {
    pub fn new(heap_type: u32) -> Self {
        Self {
            heap_type,
            max_available_descriptors: CPU_POOL_INITIAL_DESCRIPTORS,
            heaps: Vec::new(),
        }
    }

    pub const fn heap_type(&self) -> u32 {
        self.heap_type
    }

    pub const fn max_available_descriptors(&self) -> u32 {
        self.max_available_descriptors
    }

    pub fn heap_count(&self) -> usize {
        self.heaps.len()
    }

    /// Registers the initial heap (size `CPU_POOL_INITIAL_DESCRIPTORS` without doubling).
    pub fn add_initial_heap(
        &mut self,
        heap_id: u32,
        cpu_start: usize,
        increment_size: usize,
        num_descriptors: u32,
    ) {
        self.heaps.push(CpuDescriptorHeapFreeList::new(
            heap_id,
            cpu_start,
            increment_size,
            num_descriptors,
        ));
    }

    /// Tries to allocate from an existing heap; otherwise requests a new heap of size
    /// `max_available_descriptors`.
    pub fn try_allocate(&mut self) -> CpuPoolAllocResult {
        for heap in &mut self.heaps {
            if let Some(slot) = heap.allocate() {
                return CpuPoolAllocResult::Allocated(slot);
            }
        }
        CpuPoolAllocResult::NeedNewHeap {
            num_descriptors: self.max_available_descriptors,
        }
    }

    /// Registers a newly created expansion heap, doubles `max_available_descriptors`, and allocates
    /// the first slot from it.
    pub fn add_grown_heap_and_allocate(
        &mut self,
        heap_id: u32,
        cpu_start: usize,
        increment_size: usize,
        num_descriptors: u32,
    ) -> Option<CpuHandleSlot> {
        let mut heap =
            CpuDescriptorHeapFreeList::new(heap_id, cpu_start, increment_size, num_descriptors);
        let slot = heap.allocate();
        self.heaps.push(heap);
        self.max_available_descriptors = self.max_available_descriptors.saturating_mul(2);
        slot
    }

    /// Releases a handle back to the heap that owns `heap_id`.
    pub fn release(&mut self, cpu_ptr: usize, heap_id: u32) -> bool {
        for heap in &mut self.heaps {
            if heap.owns_handle(heap_id) {
                return heap.free_handle(cpu_ptr, heap_id);
            }
        }
        false
    }
}

// ============================================================================
// GPU Shader-Visible Descriptor Table Pool (`GrD3DDescriptorTableManager.cpp`)
// ============================================================================

/// Bump allocator state for a single shader-visible descriptor table heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuDescriptorHeapCursor {
    pub heap_id: u32,
    pub descriptor_count: u32,
    pub next_available: u32,
}

impl GpuDescriptorHeapCursor {
    pub const fn new(heap_id: u32, descriptor_count: u32) -> Self {
        Self {
            heap_id,
            descriptor_count,
            next_available: 0,
        }
    }

    pub const fn can_allocate(&self, count: u32) -> bool {
        self.descriptor_count.saturating_sub(self.next_available) >= count
    }

    pub const fn used(&self) -> bool {
        self.next_available > 0
    }

    pub fn allocate(&mut self, count: u32) -> Option<u32> {
        if !self.can_allocate(count) {
            return None;
        }
        let start = self.next_available;
        self.next_available += count;
        Some(start)
    }

    pub fn reset(&mut self) {
        self.next_available = 0;
    }
}

/// Growth policy for `GrD3DDescriptorTableManager::HeapPool`: doubles up to 2048.
pub const fn gpu_table_pool_grow_count(current_count: u32) -> u32 {
    let doubled = current_count.saturating_mul(2);
    if doubled > GPU_TABLE_POOL_MAX_DESCRIPTORS {
        GPU_TABLE_POOL_MAX_DESCRIPTORS
    } else {
        doubled
    }
}

/// Clamp policy used in `HeapPool::prepForSubmit`.
pub const fn gpu_table_pool_clamp_count(current_count: u32) -> u32 {
    if current_count > GPU_TABLE_POOL_MAX_DESCRIPTORS {
        GPU_TABLE_POOL_MAX_DESCRIPTORS
    } else {
        current_count
    }
}

/// Recycle policy used in `HeapPool::recycle`: keep only heaps matching current size.
pub const fn gpu_table_pool_should_recycle(
    heap_descriptor_count: u32,
    current_descriptor_count: u32,
) -> bool {
    heap_descriptor_count == current_descriptor_count
}

/// Allocation result for `GpuDescriptorTablePoolState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuTableAllocResult {
    Allocated {
        heap_id: u32,
        start_index: u32,
        was_unused: bool,
    },
    NeedNewHeap {
        descriptor_count: u32,
    },
}

/// Stateful shader-visible descriptor table heap pool (`GrD3DDescriptorTableManager::HeapPool`).
#[derive(Debug, Clone)]
pub struct GpuDescriptorTablePoolState {
    heap_type: u32,
    current_heap_descriptor_count: u32,
    heaps: Vec<GpuDescriptorHeapCursor>,
}

impl GpuDescriptorTablePoolState {
    pub fn new(heap_type: u32) -> Self {
        Self {
            heap_type,
            current_heap_descriptor_count: GPU_TABLE_POOL_INITIAL_DESCRIPTORS,
            heaps: Vec::new(),
        }
    }

    pub const fn heap_type(&self) -> u32 {
        self.heap_type
    }

    pub const fn current_heap_descriptor_count(&self) -> u32 {
        self.current_heap_descriptor_count
    }

    pub fn heap_count(&self) -> usize {
        self.heaps.len()
    }

    pub fn push_heap(&mut self, heap_id: u32, descriptor_count: u32) {
        self.heaps
            .push(GpuDescriptorHeapCursor::new(heap_id, descriptor_count));
    }

    /// Back-to-front allocation matching `GrD3DDescriptorTableManager::HeapPool::allocateTable`.
    /// Pops exhausted heaps from the stack. If empty, doubles `current_heap_descriptor_count`
    /// (capped at 2048) and returns `NeedNewHeap`.
    pub fn try_allocate(&mut self, count: u32) -> GpuTableAllocResult {
        while let Some(top) = self.heaps.last_mut() {
            if top.can_allocate(count) {
                let was_unused = !top.used();
                let start_index = top.allocate(count).unwrap_or(0);
                return GpuTableAllocResult::Allocated {
                    heap_id: top.heap_id,
                    start_index,
                    was_unused,
                };
            }
            self.heaps.pop();
        }
        self.current_heap_descriptor_count =
            gpu_table_pool_grow_count(self.current_heap_descriptor_count);
        GpuTableAllocResult::NeedNewHeap {
            descriptor_count: self.current_heap_descriptor_count,
        }
    }

    /// Pops the active heap if used, and returns `Some(descriptor_count)` if a replacement heap
    /// must be created (`HeapPool::prepForSubmit`).
    pub fn prep_for_submit(&mut self) -> Option<u32> {
        if let Some(top) = self.heaps.last() {
            if top.used() {
                self.heaps.pop();
            }
        }
        if self.heaps.is_empty() {
            self.current_heap_descriptor_count =
                gpu_table_pool_clamp_count(self.current_heap_descriptor_count);
            Some(self.current_heap_descriptor_count)
        } else {
            None
        }
    }

    /// Recycles a finished heap if its descriptor count matches `current_heap_descriptor_count`.
    /// Returns `true` if kept (and reset), `false` if discarded.
    pub fn recycle(&mut self, heap_id: u32, descriptor_count: u32) -> bool {
        if gpu_table_pool_should_recycle(descriptor_count, self.current_heap_descriptor_count) {
            self.heaps
                .push(GpuDescriptorHeapCursor::new(heap_id, descriptor_count));
            true
        } else {
            false
        }
    }
}
