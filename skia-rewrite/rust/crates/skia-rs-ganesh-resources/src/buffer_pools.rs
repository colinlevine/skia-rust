//! Safe Rust port of Ganesh GPU buffer allocation pools & helpers:
//! - `src/gpu/ganesh/GrBufferAllocPool.cpp`
//! - `src/gpu/ganesh/GrRingBuffer.cpp`
//! - `src/gpu/ganesh/GrStagingBufferManager.cpp`
//! - `src/gpu/ganesh/GrVertexChunkArray.cpp`
//! - `src/gpu/ganesh/GrEagerVertexAllocator.cpp`
//! - `src/gpu/ganesh/GrMeshBuffers.cpp`
//! - `src/gpu/ganesh/GrClientMappedBufferManager.cpp`

/// Default per-block allocation size (32 KiB), matching `GrBufferAllocPool::kDefaultBufferSize`.
pub const DEFAULT_BUFFER_SIZE: usize = 1 << 15;

/// Largest dynamic midpoint bin (1.5 GiB) that fits in signed 32-bit int after rounding,
/// matching `GrBufferAllocPool::kMaxBlockSize`.
pub const MAX_BLOCK_SIZE: usize = (1usize << 30) + (1usize << 29);

/// GPU API alignment for indirect draw command offsets (`kIndirectCommandAlignment`).
pub const INDIRECT_COMMAND_ALIGNMENT: usize = 4;

/// Tightly packed byte size of `GrDrawIndirectCommand`.
pub const SIZEOF_DRAW_INDIRECT_COMMAND: usize = 16;

/// Tightly packed byte size of `GrDrawIndexedIndirectCommand`.
pub const SIZEOF_DRAW_INDEXED_INDIRECT_COMMAND: usize = 20;

/// Cap for initial heuristic vertex chunk preallocation (512 KiB).
pub const MAX_INITIAL_PREALLOC_BYTES: usize = 16 * DEFAULT_BUFFER_SIZE;

/// Cap for subsequent vertex chunk growth (16 MiB).
pub const MAX_CHUNK_GROWTH_BYTES: usize = 512 * DEFAULT_BUFFER_SIZE;

// ============================================================================
// Alignment & Safe Arithmetic Helpers (`GrBufferAllocPool.cpp`)
// ============================================================================

/// Exact port of `align_up_pad(size_t x, size_t alignment)`.
#[inline]
pub const fn align_up_pad(x: usize, alignment: usize) -> usize {
    if alignment == 0 {
        return 0;
    }
    (alignment - (x % alignment)) % alignment
}

/// Exact port of `align_down(size_t x, size_t alignment)`.
#[inline]
pub const fn align_down(x: usize, alignment: usize) -> usize {
    if alignment == 0 {
        return 0;
    }
    (x / alignment) * alignment
}

/// Exact port of `SkAlignTo(size_t x, size_t alignment)` with wrapping addition for ring head.
#[inline]
pub const fn align_to_wrapping(x: usize, alignment: usize) -> usize {
    if alignment <= 1 {
        return x;
    }
    let rem = x % alignment;
    if rem == 0 {
        x
    } else {
        x.wrapping_add(alignment - rem)
    }
}

/// Result of attempting to satisfy `GrBufferAllocPool::makeSpace` from the current active block.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MakeSpaceInBlock {
    /// Invalid parameters or arithmetic overflow — fail immediately without allocating a block.
    InvalidOrOverflow,
    /// Fits in current block with zero-filled `pad` bytes starting at `used_bytes`, returning
    /// aligned `offset = used_bytes + pad` and consuming `aligned_size = pad + size` bytes.
    FitsInCurrent {
        used_bytes: usize,
        pad: usize,
        offset: usize,
        aligned_size: usize,
    },
    /// Needs a new block of at least `size` bytes.
    NeedNewBlock,
}

/// Evaluates whether `makeSpace(size, alignment)` fits in the current active block.
pub const fn plan_make_space(
    size: usize,
    alignment: usize,
    has_active_ptr: bool,
    block_size: usize,
    block_bytes_free: usize,
) -> MakeSpaceInBlock {
    if size == 0 || alignment == 0 {
        return MakeSpaceInBlock::InvalidOrOverflow;
    }
    if has_active_ptr {
        let used_bytes = block_size.saturating_sub(block_bytes_free);
        let pad = align_up_pad(used_bytes, alignment);
        match pad.checked_add(size) {
            None => return MakeSpaceInBlock::InvalidOrOverflow,
            Some(aligned_size) => {
                if aligned_size <= block_bytes_free {
                    return MakeSpaceInBlock::FitsInCurrent {
                        used_bytes,
                        pad,
                        offset: used_bytes + pad,
                        aligned_size,
                    };
                }
            }
        }
    }
    MakeSpaceInBlock::NeedNewBlock
}

/// Result of planning `GrBufferAllocPool::makeSpaceAtLeast`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MakeSpaceAtLeastPlan {
    InvalidOrOverflow,
    UseCurrentBlock {
        used_bytes: usize,
        pad: usize,
    },
    CreateNewBlock {
        request_size: usize,
    },
}

/// Evaluates `GrBufferAllocPool::makeSpaceAtLeast(minSize, fallbackSize, alignment)`.
pub const fn plan_make_space_at_least(
    min_size: usize,
    fallback_size: usize,
    alignment: usize,
    has_active_block: bool,
    block_size: usize,
    block_bytes_free: usize,
) -> MakeSpaceAtLeastPlan {
    if min_size == 0 || alignment == 0 || fallback_size < min_size {
        return MakeSpaceAtLeastPlan::InvalidOrOverflow;
    }
    let min_aligned_size = match min_size.checked_add(align_up_pad(min_size, alignment)) {
        Some(v) => v,
        None => return MakeSpaceAtLeastPlan::InvalidOrOverflow,
    };

    if has_active_block {
        let used_bytes = block_size.saturating_sub(block_bytes_free);
        let pad = align_up_pad(used_bytes, alignment);
        let required_free = match min_aligned_size.checked_add(pad) {
            Some(v) => v,
            None => return MakeSpaceAtLeastPlan::InvalidOrOverflow,
        };
        if required_free <= block_bytes_free {
            return MakeSpaceAtLeastPlan::UseCurrentBlock { used_bytes, pad };
        }
    }

    let request_size = if fallback_size > min_aligned_size {
        fallback_size
    } else {
        min_aligned_size
    };
    MakeSpaceAtLeastPlan::CreateNewBlock { request_size }
}

/// Computes the final block allocation size for `GrBufferAllocPool::createBlock(requestSize)`.
#[inline]
pub const fn compute_create_block_size(request_size: usize) -> Option<usize> {
    if request_size > MAX_BLOCK_SIZE {
        return None;
    }
    if request_size < DEFAULT_BUFFER_SIZE {
        Some(DEFAULT_BUFFER_SIZE)
    } else {
        Some(request_size)
    }
}

/// Validates that a returned buffer satisfies `GrBufferAllocPool::createBlock`'s defensive check:
/// `bufferSize >= requestedSize && bufferSize <= i32::MAX`.
#[inline]
pub const fn is_valid_allocated_block_size(actual_buffer_size: usize, requested_size: usize) -> bool {
    actual_buffer_size >= requested_size && actual_buffer_size <= (i32::MAX as usize)
}

/// Computes `GrBufferAllocPool::putBack(bytes)` result: `(new_bytes_free, new_bytes_in_use, should_destroy_block)`.
#[inline]
pub const fn plan_put_back(
    bytes: usize,
    block_size: usize,
    block_bytes_free: usize,
    bytes_in_use: usize,
) -> (usize, usize, bool) {
    if bytes == 0 {
        return (block_bytes_free, bytes_in_use, false);
    }
    let new_free = block_bytes_free + bytes;
    let new_in_use = bytes_in_use.saturating_sub(bytes);
    let destroy = new_free == block_size;
    (new_free, new_in_use, destroy)
}

/// Determines whether `GrBufferAllocPool` should map a GPU buffer directly (vs using CPU staging).
#[inline]
pub const fn should_map_gpu_buffer(
    map_buffer_flags: u32,
    size: usize,
    buffer_map_threshold: usize,
) -> bool {
    map_buffer_flags != 0 && size > buffer_map_threshold
}

/// Determines whether `GrBufferAllocPool::getBuffer` should allocate a CPU buffer.
#[inline]
pub const fn should_use_cpu_buffer(
    prefer_client_side_dynamic: bool,
    is_draw_indirect: bool,
    use_client_side_indirect: bool,
) -> bool {
    prefer_client_side_dynamic || (is_draw_indirect && use_client_side_indirect)
}

/// Overflow-safe byte size computation for `GrVertexBufferAllocPool::makeSpace`.
#[inline]
pub const fn vertex_make_space_bytes(vertex_size: usize, vertex_count: i32) -> Option<usize> {
    if vertex_size == 0 || vertex_count <= 0 {
        return None;
    }
    vertex_size.checked_mul(vertex_count as usize)
}

/// Overflow-safe byte size computation for `GrVertexBufferAllocPool::makeSpaceAtLeast`.
#[inline]
pub const fn vertex_make_space_at_least_bytes(
    vertex_size: usize,
    min_vertex_count: i32,
    fallback_vertex_count: i32,
) -> Option<(usize, usize)> {
    if vertex_size == 0 || min_vertex_count <= 0 || fallback_vertex_count < min_vertex_count {
        return None;
    }
    let min_bytes = match vertex_size.checked_mul(min_vertex_count as usize) {
        Some(v) => v,
        None => return None,
    };
    let fallback_bytes = match vertex_size.checked_mul(fallback_vertex_count as usize) {
        Some(v) => v,
        None => return None,
    };
    Some((min_bytes, fallback_bytes))
}

/// Overflow-safe byte size computation for `GrIndexBufferAllocPool::makeSpace`.
#[inline]
pub const fn index_make_space_bytes(index_count: i32) -> Option<usize> {
    if index_count <= 0 {
        return None;
    }
    (index_count as usize).checked_mul(core::mem::size_of::<u16>())
}

/// Overflow-safe byte size computation for `GrIndexBufferAllocPool::makeSpaceAtLeast`.
#[inline]
pub const fn index_make_space_at_least_bytes(
    min_index_count: i32,
    fallback_index_count: i32,
) -> Option<(usize, usize)> {
    if min_index_count <= 0 || fallback_index_count < min_index_count {
        return None;
    }
    let min_bytes = match (min_index_count as usize).checked_mul(core::mem::size_of::<u16>()) {
        Some(v) => v,
        None => return None,
    };
    let fallback_bytes = match (fallback_index_count as usize).checked_mul(core::mem::size_of::<u16>())
    {
        Some(v) => v,
        None => return None,
    };
    Some((min_bytes, fallback_bytes))
}

/// Overflow-safe byte size computation for `GrDrawIndirectBufferAllocPool` (non-indexed).
#[inline]
pub const fn draw_indirect_bytes(draw_count: i32) -> Option<usize> {
    if draw_count <= 0 {
        return None;
    }
    (draw_count as usize).checked_mul(SIZEOF_DRAW_INDIRECT_COMMAND)
}

/// Overflow-safe byte size computation for `GrDrawIndirectBufferAllocPool` (indexed).
#[inline]
pub const fn draw_indexed_indirect_bytes(draw_count: i32) -> Option<usize> {
    if draw_count <= 0 {
        return None;
    }
    (draw_count as usize).checked_mul(SIZEOF_DRAW_INDEXED_INDIRECT_COMMAND)
}

/// Slot selection for `GrBufferAllocPool::CpuBufferCache::makeBuffer`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CpuCacheSlotAction {
    /// Invalid size (0).
    ReturnNull,
    /// Reuse existing unique cached buffer at `slot`.
    ReuseSlot(usize),
    /// Allocate a new cached buffer at `slot`.
    FillNewSlot(usize),
    /// Allocate a temporary uncached buffer.
    AllocTemp,
}

/// Exact port of `GrBufferAllocPool::CpuBufferCache::makeBuffer` slot scan.
/// `slot_states`: `(has_buffer, is_unique)` for each slot `0..max_buffers_to_cache`.
pub fn select_cpu_cache_slot(size: usize, slot_states: &[(bool, bool)]) -> CpuCacheSlotAction {
    if size == 0 {
        return CpuCacheSlotAction::ReturnNull;
    }
    if size == DEFAULT_BUFFER_SIZE {
        let mut last_unique: Option<usize> = None;
        let mut first_empty: Option<usize> = None;
        for (i, &(has_buf, is_unique)) in slot_states.iter().enumerate() {
            if !has_buf {
                first_empty = Some(i);
                break;
            }
            if is_unique {
                last_unique = Some(i);
            }
        }
        if let Some(slot) = last_unique {
            return CpuCacheSlotAction::ReuseSlot(slot);
        }
        if let Some(slot) = first_empty {
            return CpuCacheSlotAction::FillNewSlot(slot);
        }
    }
    CpuCacheSlotAction::AllocTemp
}

// ============================================================================
// GrRingBuffer (`src/gpu/ganesh/GrRingBuffer.cpp`)
// ============================================================================

/// Exact port of `GrRingBuffer::getAllocationOffset(size_t size)`.
///
/// Returns `Some((offset, new_head))` if space is available, or `None` if no space
/// (equivalent to returning `fTotalSize` in C++).
#[inline]
pub const fn ring_get_allocation_offset(
    total_size: usize,
    alignment: usize,
    mut head: usize,
    tail: usize,
    size: usize,
) -> Option<(usize, usize)> {
    debug_assert!(total_size.is_power_of_two());
    let mask = total_size - 1;
    let mut mod_head = head & mask;
    let mod_tail = tail & mask;

    let full = head != tail && mod_head == mod_tail;
    if full {
        return None;
    }

    if mod_head >= mod_tail {
        // Case 1: free space lies at the end and/or beginning of the buffer
        if total_size - mod_head < size {
            if mod_tail < size {
                return None;
            }
            head = head.wrapping_add(total_size - mod_head);
            mod_head = 0;
        }
    } else if mod_tail - mod_head < size {
        // Case 2: free space lies in the middle of the buffer
        return None;
    }

    let new_head = align_to_wrapping(head.wrapping_add(size), alignment);
    Some((mod_head, new_head))
}

/// Safe Rust ring buffer state machine mirroring `GrRingBuffer`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RingBufferState {
    pub total_size: usize,
    pub alignment: usize,
    pub head: usize,
    pub tail: usize,
    pub gen_id: u64,
    pub new_allocation: bool,
}

/// Action returned by `RingBufferState::suballocate`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RingSuballocateAction {
    /// Satisfied in current buffer at `offset`.
    ReuseCurrent { offset: usize },
    /// Need to create a new GPU buffer of `new_total_size` (moving old buffer to `previous_buffers`
    /// if `had_current_buffer`), then allocate at `offset` (always 0).
    CreateNewBuffer {
        new_total_size: usize,
        offset: usize,
        new_gen_id: u64,
    },
}

impl RingBufferState {
    pub const fn new(total_size: usize, alignment: usize) -> Self {
        Self {
            total_size,
            alignment,
            head: 0,
            tail: 0,
            gen_id: 0,
            new_allocation: false,
        }
    }

    pub fn suballocate(&mut self, size: usize, has_current_buffer: bool) -> RingSuballocateAction {
        self.new_allocation = true;
        if has_current_buffer {
            if let Some((offset, new_head)) =
                ring_get_allocation_offset(self.total_size, self.alignment, self.head, self.tail, size)
            {
                self.head = new_head;
                return RingSuballocateAction::ReuseCurrent { offset };
            }
            self.total_size = self.total_size.saturating_mul(2);
        }
        self.head = 0;
        self.tail = 0;
        self.gen_id = self.gen_id.wrapping_add(1);
        let (offset, new_head) =
            ring_get_allocation_offset(self.total_size, self.alignment, self.head, self.tail, size)
                .unwrap_or((0, align_to_wrapping(size, self.alignment)));
        self.head = new_head;
        RingSuballocateAction::CreateNewBuffer {
            new_total_size: self.total_size,
            offset,
            new_gen_id: self.gen_id,
        }
    }

    pub fn finish_submit(&mut self, submit_gen_id: u64, last_head: usize) -> bool {
        if submit_gen_id == self.gen_id {
            self.tail = last_head;
            true
        } else {
            false
        }
    }
}

// ============================================================================
// GrStagingBufferManager (`src/gpu/ganesh/GrStagingBufferManager.cpp`)
// ============================================================================

/// Result of searching existing staging buffers for a slice.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StagingSlicePlan {
    /// Use existing staging buffer `buffer_index` at `offset`, advancing its offset to `next_offset`.
    UseExisting {
        buffer_index: usize,
        offset: usize,
        next_offset: usize,
    },
    /// Allocate a new staging buffer of `new_buffer_size` bytes and use offset 0, advancing to `size`.
    AllocateNew {
        new_buffer_size: usize,
        next_offset: usize,
    },
}

/// Exact port of `GrStagingBufferManager::allocateStagingBufferSlice` search & alignment logic.
/// `buffers`: slice of `(total_buffer_size, current_offset)` for each active staging buffer.
pub fn plan_staging_buffer_slice(
    buffers: &[(usize, usize)],
    size: usize,
    required_alignment: usize,
    min_staging_buffer_size: usize,
) -> StagingSlicePlan {
    let align = required_alignment.max(1);
    for (i, &(total_size, current_offset)) in buffers.iter().enumerate() {
        // Exact formula: ((currentOffset + requiredAlignment - 1) / requiredAlignment) * requiredAlignment
        if let Some(sum) = current_offset.checked_add(align - 1) {
            let offset = (sum / align) * align;
            if offset <= total_size && total_size - offset >= size {
                return StagingSlicePlan::UseExisting {
                    buffer_index: i,
                    offset,
                    next_offset: offset + size,
                };
            }
        }
    }
    let new_buffer_size = size.max(min_staging_buffer_size);
    StagingSlicePlan::AllocateNew {
        new_buffer_size,
        next_offset: size,
    }
}

// ============================================================================
// GrVertexChunkArray (`src/gpu/ganesh/GrVertexChunkArray.cpp`)
// ============================================================================

/// Exact port of `GrVertexChunkBuilder::allocChunk` pre-allocation cap & request calculation.
#[inline]
pub fn vertex_chunk_prepare_alloc(
    is_first_chunk: bool,
    stride: usize,
    min_count: i32,
    current_min_vertices_per_chunk: i32,
) -> (i32 /*clamped_min_per_chunk*/, i32 /*min_alloc_count*/) {
    let mut min_per_chunk = current_min_vertices_per_chunk;
    if is_first_chunk {
        let max_initial = ((MAX_INITIAL_PREALLOC_BYTES / stride) as i32).max(1);
        if min_per_chunk > max_initial {
            min_per_chunk = max_initial;
        }
    }
    let min_alloc_count = min_count.max(min_per_chunk);
    (min_per_chunk, min_alloc_count)
}

/// Exact port of `GrVertexChunkBuilder::allocChunk` retry fallback calculation.
#[inline]
pub fn vertex_chunk_fallback_min(stride: usize, min_count: i32) -> i32 {
    min_count.max((DEFAULT_BUFFER_SIZE / stride) as i32)
}

/// Exact port of `GrVertexChunkBuilder::allocChunk` 2x growth cap calculation.
#[inline]
pub fn vertex_chunk_grow_min(stride: usize, current_min_vertices_per_chunk: i32) -> i32 {
    let max_vertices_per_chunk = ((MAX_CHUNK_GROWTH_BYTES / stride) as i32).max(1);
    if max_vertices_per_chunk / 2 > current_min_vertices_per_chunk {
        current_min_vertices_per_chunk * 2
    } else {
        max_vertices_per_chunk
    }
}

// ============================================================================
// GrEagerVertexAllocator (`src/gpu/ganesh/GrEagerVertexAllocator.cpp`)
// ============================================================================

/// Computes how many unused vertices to return to `GrMeshDrawTarget::putBackVertices`.
#[inline]
pub const fn eager_dynamic_put_back_count(lock_count: i32, actual_count: i32) -> i32 {
    lock_count - actual_count
}

/// Computes reallocation byte size for `GrCpuVertexAllocator::unlock`.
#[inline]
pub const fn eager_cpu_realloc_bytes(actual_count: i32, stride: usize) -> usize {
    if actual_count <= 0 {
        0
    } else {
        (actual_count as usize).saturating_mul(stride)
    }
}

// ============================================================================
// GrMeshBuffers (`src/gpu/ganesh/GrMeshBuffers.cpp`)
// ============================================================================

/// Upload path selected by `GrMeshBuffer::onUpdate`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MeshBufferUpdatePath {
    /// Context null or mismatched — reject update.
    Invalid = 0,
    /// Backend lacks buffer-to-buffer transfer — schedule `newBufferUpdateTask`.
    DirectUpdateTask = 1,
    /// Backend supports buffer-to-buffer transfer — try staging slice, fallback to XferCpuToGpu.
    TransferTask = 2,
}

#[inline]
pub const fn select_mesh_buffer_update_path(
    context_valid_and_matches: bool,
    transfer_b2b_supported: bool,
) -> MeshBufferUpdatePath {
    if !context_valid_and_matches {
        return MeshBufferUpdatePath::Invalid;
    }
    if !transfer_b2b_supported {
        MeshBufferUpdatePath::DirectUpdateTask
    } else {
        MeshBufferUpdatePath::TransferTask
    }
}

// ============================================================================
// GrClientMappedBufferManager (`src/gpu/ganesh/GrClientMappedBufferManager.cpp`)
// ============================================================================

/// Exact port of `SkShouldPostMessageToBus` for `GrClientMappedBufferManager::BufferFinishedMessage`.
#[inline]
pub const fn should_post_buffer_finished_message(
    intended_recipient: u32,
    potential_recipient: u32,
) -> bool {
    intended_recipient == potential_recipient
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_alloc_pool_alignment_and_overflow() {
        assert_eq!(align_up_pad(0, 16), 0);
        assert_eq!(align_up_pad(1, 16), 15);
        assert_eq!(align_up_pad(16, 16), 0);
        assert_eq!(align_down(35, 16), 32);

        // Fits in current block with padding
        assert_eq!(
            plan_make_space(24, 16, true, 1024, 1020),
            MakeSpaceInBlock::FitsInCurrent {
                used_bytes: 4,
                pad: 12,
                offset: 16,
                aligned_size: 36,
            }
        );
        // Overflow in pad + size
        assert_eq!(
            plan_make_space(usize::MAX, 16, true, 1024, 1020),
            MakeSpaceInBlock::InvalidOrOverflow
        );
        // Max block size cap
        assert_eq!(compute_create_block_size(100), Some(DEFAULT_BUFFER_SIZE));
        assert_eq!(compute_create_block_size(MAX_BLOCK_SIZE), Some(MAX_BLOCK_SIZE));
        assert_eq!(compute_create_block_size(MAX_BLOCK_SIZE + 1), None);
    }

    #[test]
    fn make_space_at_least_and_put_back() {
        // Active block with 500 bytes free (used=524), alignment=16 -> pad=4, min_size=100 -> min_aligned=112 -> req=116 <= 500
        assert_eq!(
            plan_make_space_at_least(100, 256, 16, true, 1024, 500),
            MakeSpaceAtLeastPlan::UseCurrentBlock {
                used_bytes: 524,
                pad: 4,
            }
        );
        // Not enough free -> create new block of max(fallback, min_aligned)
        assert_eq!(
            plan_make_space_at_least(100, 256, 16, true, 1024, 64),
            MakeSpaceAtLeastPlan::CreateNewBlock { request_size: 256 }
        );
        // Put back all bytes -> destroys block
        assert_eq!(plan_put_back(128, 1024, 896, 128), (1024, 0, true));
        assert_eq!(plan_put_back(64, 1024, 896, 128), (960, 64, false));
    }

    #[test]
    fn ring_buffer_wraparound_and_growth() {
        let mut ring = RingBufferState::new(64, 16);
        // Initial allocation creates buffer
        let a1 = ring.suballocate(20, false);
        assert_eq!(
            a1,
            RingSuballocateAction::CreateNewBuffer {
                new_total_size: 64,
                offset: 0,
                new_gen_id: 1,
            }
        );
        assert_eq!(ring.head, 32); // 20 aligned to 16 -> 32

        // Second allocation fits at offset 32..64
        let a2 = ring.suballocate(24, true);
        assert_eq!(a2, RingSuballocateAction::ReuseCurrent { offset: 32 });
        assert_eq!(ring.head, 64);

        // Buffer is now full (head=64, tail=0 -> modHead=0, modTail=0, head!=tail)
        // Release first 32 bytes via finish_submit
        assert!(ring.finish_submit(1, 32));
        // Now tail=32, head=64 (modHead=0, modTail=32) -> middle has 32 bytes!
        let a3 = ring.suballocate(16, true);
        assert_eq!(a3, RingSuballocateAction::ReuseCurrent { offset: 0 });
        assert_eq!(ring.head, 80);

        // Request 48 bytes -> doesn't fit -> doubles to 128 and increments gen_id to 2!
        let a4 = ring.suballocate(48, true);
        assert_eq!(
            a4,
            RingSuballocateAction::CreateNewBuffer {
                new_total_size: 128,
                offset: 0,
                new_gen_id: 2,
            }
        );
        // Stale gen_id 1 finish_submit is ignored!
        assert!(!ring.finish_submit(1, 80));
        assert_eq!(ring.tail, 0);
    }

    #[test]
    fn staging_buffer_alignment_and_growth() {
        let bufs = vec![(256, 200), (256, 10)];
        // Buf 0: align(200, 16)=208, remaining=48 < 64. Buf 1: align(10, 16)=16, remaining=240 >= 64
        assert_eq!(
            plan_staging_buffer_slice(&bufs, 64, 16, 512),
            StagingSlicePlan::UseExisting {
                buffer_index: 1,
                offset: 16,
                next_offset: 80,
            }
        );
        // Too large for both -> allocate new of max(size, min_staging_size)
        assert_eq!(
            plan_staging_buffer_slice(&bufs, 300, 16, 512),
            StagingSlicePlan::AllocateNew {
                new_buffer_size: 512,
                next_offset: 300,
            }
        );
    }

    #[test]
    fn vertex_chunk_prealloc_and_growth() {
        // Stride 32 bytes -> max initial = 512 KiB / 32 = 16384
        let (clamped, alloc) = vertex_chunk_prepare_alloc(true, 32, 10, 100_000);
        assert_eq!(clamped, 16384);
        assert_eq!(alloc, 16384);
        // Growth doubles until 16 MiB / 32 = 524288
        assert_eq!(vertex_chunk_grow_min(32, 16384), 32768);
        assert_eq!(vertex_chunk_grow_min(32, 300_000), 524_288);
        assert_eq!(vertex_chunk_fallback_min(32, 10), 1024);
        assert_eq!(vertex_chunk_fallback_min(65536, 5), 5);
    }

    #[test]
    fn cpu_cache_slot_and_typed_pool_overflows() {
        assert_eq!(select_cpu_cache_slot(0, &[]), CpuCacheSlotAction::ReturnNull);
        assert_eq!(
            select_cpu_cache_slot(DEFAULT_BUFFER_SIZE, &[(true, false), (false, false)]),
            CpuCacheSlotAction::FillNewSlot(1)
        );
        // Picks last unique slot (matching C++ loop semantics)
        assert_eq!(
            select_cpu_cache_slot(
                DEFAULT_BUFFER_SIZE,
                &[(true, true), (true, false), (true, true)]
            ),
            CpuCacheSlotAction::ReuseSlot(2)
        );
        assert_eq!(
            select_cpu_cache_slot(1024, &[(false, false)]),
            CpuCacheSlotAction::AllocTemp
        );

        assert_eq!(vertex_make_space_bytes(0, 10), None);
        assert_eq!(vertex_make_space_bytes(16, -1), None);
        assert_eq!(vertex_make_space_bytes(16, 4), Some(64));
        assert_eq!(index_make_space_bytes(6), Some(12));
        assert_eq!(draw_indirect_bytes(3), Some(48));
        assert_eq!(draw_indexed_indirect_bytes(3), Some(60));
        assert_eq!(
            select_mesh_buffer_update_path(false, true),
            MeshBufferUpdatePath::Invalid
        );
        assert_eq!(
            select_mesh_buffer_update_path(true, false),
            MeshBufferUpdatePath::DirectUpdateTask
        );
        assert_eq!(
            select_mesh_buffer_update_path(true, true),
            MeshBufferUpdatePath::TransferTask
        );
        assert!(should_post_buffer_finished_message(42, 42));
        assert!(!should_post_buffer_finished_message(42, 43));
    }

    #[test]
    fn ring_buffer_unbounded_wrap_near_usize_max() {
        // Test wrapping right across usize::MAX with power-of-two total_size=64
        let total = 64usize;
        let head = usize::MAX - 31; // mod 64 == 32
        let tail = usize::MAX - 47; // mod 64 == 16
        // modHead=32 >= modTail=16 -> 32 bytes at end (32..64), request 16 -> offset 32, new_head wraps!
        let (off, new_head) = ring_get_allocation_offset(total, 16, head, tail, 16).unwrap();
        assert_eq!(off, 32);
        assert_eq!(new_head, head.wrapping_add(16));
    }
}
