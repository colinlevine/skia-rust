//! Safe Rust port of `src/gpu/graphite/buffer/`:
//! - `Buffer.cpp`
//! - `BufferManager.cpp` (`BufferAligner`, `BufferSubAllocator`, `DrawBufferManager`, `StaticBufferManager`)
//! - `ClientMappedBufferManager.cpp`
//! - `UploadBufferManager.cpp`

use crate::{align4_usize, align_non_pow2_u32, align_to_u32, is_pow2_u32};

/// Matches `kReusedBufferSize = 64 << 10` in `UploadBufferManager.cpp`.
pub const UPLOAD_REUSED_BUFFER_SIZE: u32 = 64 << 10;

/// Matches `kMaxStaticDataSize = 7 << 10` in `BufferManager.cpp`.
pub const MAX_STATIC_DATA_SIZE: u32 = 7 << 10;

/// Matches `skgpu::graphite::BufferType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BufferType {
    Vertex = 0,
    Index = 1,
    XferCpuToGpu = 2,
    XferGpuToCpu = 3,
    Uniform = 4,
    Storage = 5,
    Query = 6,
    Indirect = 7,
    VertexStorage = 8,
    IndexStorage = 9,
}

impl BufferType {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Vertex,
            1 => Self::Index,
            2 => Self::XferCpuToGpu,
            3 => Self::XferGpuToCpu,
            4 => Self::Uniform,
            5 => Self::Storage,
            6 => Self::Query,
            7 => Self::Indirect,
            8 => Self::VertexStorage,
            _ => Self::IndexStorage,
        }
    }
}

/// Matches `skgpu::graphite::AccessPattern`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AccessPattern {
    GpuOnly = 0,
    HostVisible = 1,
    GpuOnlyCopySrc = 2,
}

/// Matches `skgpu::graphite::Shareable`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Shareable {
    No = 0,
    Scratch = 1,
    Yes = 2,
}

impl Shareable {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::No,
            1 => Self::Scratch,
            _ => Self::Yes,
        }
    }
}

/// Matches `skgpu::graphite::StaticBufferManager::FinishResult`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StaticFinishResult {
    Failure = 0,
    Success = 1,
    NoWork = 2,
}

// ============================================================================
// BufferAligner (`BufferManager.h`)
// ============================================================================

#[inline]
const fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Exact port of `BufferAligner::ValidateCountAndStride`.
#[inline]
pub fn validate_count_and_stride(
    count: usize,
    stride: usize,
    headroom: usize,
    alignment: u32,
) -> u32 {
    let count64 = count as u64;
    let stride64 = stride as u64;
    let max_u32 = u32::MAX as u64;
    if count64 > max_u32 || stride64 > max_u32 {
        return 0;
    }
    let bytes64 = count64 * stride64;
    let headroom64 = headroom as u64;
    let bytes_with_headroom64 = headroom64.max(bytes64);
    let align_plus_one = (alignment as u64) + 1;
    if bytes64 > max_u32
        || headroom64 > max_u32
        || align_plus_one > max_u32
        || bytes_with_headroom64 > max_u32 - align_plus_one
    {
        return 0;
    }
    bytes_with_headroom64 as u32
}

/// Exact port of `BufferAligner::LcmAlignment`.
#[inline]
pub const fn lcm_alignment(align_maybe_pow2: u32, align_prob_non_pow2: u32) -> u32 {
    debug_assert!(align_maybe_pow2 != 0 && align_prob_non_pow2 != 0);
    if align_maybe_pow2 == 1
        || align_maybe_pow2 == align_prob_non_pow2
        || (is_pow2_u32(align_maybe_pow2)
            && align_prob_non_pow2 > align_maybe_pow2
            && (align_prob_non_pow2 & (align_maybe_pow2 - 1)) == 0)
    {
        align_prob_non_pow2
    } else {
        let a = align_maybe_pow2 as u64;
        let b = align_prob_non_pow2 as u64;
        ((a / gcd_u64(a, b)) * b) as u32
    }
}

// ============================================================================
// Buffer (`Buffer.cpp`) & ClientMappedBufferManager (`ClientMappedBufferManager.cpp`)
// ============================================================================

/// Returns true if `Buffer::map()` needs to invoke `onMap()`.
#[inline]
pub const fn buffer_should_call_on_map(is_mapped: bool) -> bool {
    !is_mapped
}

/// Default `Buffer::isUnmappable()` implementation.
#[inline]
pub const fn buffer_default_is_unmappable(is_mapped: bool) -> bool {
    is_mapped
}

/// Exact port of `SkShouldPostMessageToBus` in `ClientMappedBufferManager.cpp`.
#[inline]
pub const fn client_mapped_should_post_message(
    intended_recipient: u32,
    potential_recipient: u32,
) -> bool {
    intended_recipient == potential_recipient
}

// ============================================================================
// UploadBufferManager (`UploadBufferManager.cpp`)
// ============================================================================

/// Decision tag for `UploadBufferManager::makeBindInfo`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UploadAllocAction {
    /// Request failed (e.g. `requiredBytes` does not fit in `u32`).
    Fail = 0,
    /// Allocate a dedicated `kXferCpuToGpu` buffer of size `alloc_size`.
    Dedicated = 1,
    /// Reuse existing `fReusedBuffer` at `offset` with size `bind_size`.
    ReuseExisting = 2,
    /// Optionally push old `fReusedBuffer` to `fUsedBuffers`, allocate a new 64KB reused buffer,
    /// bind at offset 0 with size `bind_size`.
    AllocateReused = 3,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UploadAllocPlan {
    pub action: UploadAllocAction,
    pub flush_old_reused: bool,
    pub alloc_size: u32,
    pub bind_offset: u32,
    pub bind_size: u32,
    pub new_reused_offset: u32,
}

/// Exact port of the suballocation & alignment state machine in
/// `UploadBufferManager::makeBindInfo`.
pub fn plan_upload_bind_info(
    required_bytes: usize,
    required_alignment: usize,
    min_alignment: u32,
    has_reused_buffer: bool,
    reused_buffer_size: usize,
    reused_buffer_offset: u32,
) -> UploadAllocPlan {
    if required_bytes > u32::MAX as usize {
        return UploadAllocPlan {
            action: UploadAllocAction::Fail,
            flush_old_reused: false,
            alloc_size: 0,
            bind_offset: 0,
            bind_size: 0,
            new_reused_offset: reused_buffer_offset,
        };
    }

    let required_alignment32 = (required_alignment as u32).max(min_alignment);
    let required_bytes32 = align_non_pow2_u32(required_bytes as u32, required_alignment32);

    if required_bytes32 > UPLOAD_REUSED_BUFFER_SIZE {
        return UploadAllocPlan {
            action: UploadAllocAction::Dedicated,
            flush_old_reused: false,
            alloc_size: required_bytes32,
            bind_offset: 0,
            bind_size: required_bytes32,
            new_reused_offset: reused_buffer_offset,
        };
    }

    let aligned_offset = align_non_pow2_u32(reused_buffer_offset, required_alignment32);
    let need_flush_old = has_reused_buffer
        && ((aligned_offset as usize) > reused_buffer_size
            || (required_bytes32 as usize) > reused_buffer_size - (aligned_offset as usize));

    if !has_reused_buffer || need_flush_old {
        UploadAllocPlan {
            action: UploadAllocAction::AllocateReused,
            flush_old_reused: need_flush_old,
            alloc_size: UPLOAD_REUSED_BUFFER_SIZE,
            bind_offset: 0,
            bind_size: required_bytes32,
            new_reused_offset: required_bytes32,
        }
    } else {
        UploadAllocPlan {
            action: UploadAllocAction::ReuseExisting,
            flush_old_reused: false,
            alloc_size: 0,
            bind_offset: aligned_offset,
            bind_size: required_bytes32,
            new_reused_offset: aligned_offset + required_bytes32,
        }
    }
}

// ============================================================================
// DrawBufferManager & BufferSubAllocator (`BufferManager.cpp`)
// ============================================================================

/// Options matching `DrawBufferManager::Options`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawBufferOptions {
    pub vertex_buffer_min_size: u32,
    pub vertex_buffer_max_size: u32,
    pub index_buffer_size: u32,
    pub storage_buffer_min_size: u32,
    pub storage_buffer_max_size: u32,
    pub use_exact_buff_sizes: bool,
    pub allow_copying_gpu_only: bool,
}

impl Default for DrawBufferOptions {
    fn default() -> Self {
        Self {
            vertex_buffer_min_size: 16 << 10,
            vertex_buffer_max_size: 1 << 20,
            index_buffer_size: 2 << 10,
            storage_buffer_min_size: 2 << 10,
            storage_buffer_max_size: 1 << 20,
            use_exact_buff_sizes: false,
            allow_copying_gpu_only: false,
        }
    }
}

/// Caps alignment & mapping inputs used by `DrawBufferManager` and `StaticBufferManager`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BufferCapsInfo {
    pub draw_buffer_can_be_mapped: bool,
    pub required_uniform_buffer_alignment: u32,
    pub required_storage_buffer_alignment: u32,
    pub required_transfer_buffer_alignment: u32,
}

/// Matches `get_gpu_access_pattern` in `BufferManager.cpp`.
#[inline]
pub const fn get_gpu_access_pattern(
    is_gpu_only_access: bool,
    allow_copying_gpu_only: bool,
) -> AccessPattern {
    if is_gpu_only_access {
        if allow_copying_gpu_only {
            AccessPattern::GpuOnlyCopySrc
        } else {
            AccessPattern::GpuOnly
        }
    } else {
        AccessPattern::HostVisible
    }
}

/// Matches `minimum_alignment` in `BufferManager.cpp`.
#[inline]
pub fn minimum_alignment(
    ty: BufferType,
    use_transfer_buffers: bool,
    caps: &BufferCapsInfo,
) -> u32 {
    let mut alignment: u32 = 4;
    if ty == BufferType::Uniform {
        alignment = caps.required_uniform_buffer_alignment;
    } else if matches!(
        ty,
        BufferType::Storage
            | BufferType::VertexStorage
            | BufferType::IndexStorage
            | BufferType::Indirect
    ) {
        alignment = caps.required_storage_buffer_alignment;
    }
    if use_transfer_buffers {
        alignment = alignment.max(caps.required_transfer_buffer_alignment);
    }
    alignment
}

/// Matches `min_block_size` in `BufferManager.cpp`.
#[inline]
pub const fn min_block_size(ty: BufferType, min_alignment: u32, opts: &DrawBufferOptions) -> u32 {
    let size = match ty {
        BufferType::Index | BufferType::IndexStorage => opts.index_buffer_size,
        BufferType::Vertex | BufferType::VertexStorage => opts.vertex_buffer_min_size,
        _ => opts.storage_buffer_min_size,
    };
    if opts.use_exact_buff_sizes {
        size
    } else {
        align_to_u32(size, min_alignment)
    }
}

/// Matches `max_block_size` in `BufferManager.cpp`.
#[inline]
pub const fn max_block_size(ty: BufferType, min_alignment: u32, opts: &DrawBufferOptions) -> u32 {
    if opts.use_exact_buff_sizes {
        return min_block_size(ty, min_alignment, opts);
    }
    let size = match ty {
        BufferType::Index | BufferType::IndexStorage => opts.index_buffer_size,
        BufferType::Vertex | BufferType::VertexStorage => opts.vertex_buffer_max_size,
        _ => opts.storage_buffer_max_size,
    };
    align_to_u32(size, min_alignment)
}

/// Computed `DrawBufferManager::BufferState` configuration.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BufferStateConfig {
    pub access_pattern: AccessPattern,
    pub use_transfer_buffer: bool,
    pub min_alignment: u32,
    pub min_block_size: u32,
    pub max_block_size: u32,
}

/// Computes all immutable parameters of `DrawBufferManager::BufferState`.
pub fn compute_buffer_state_config(
    ty: BufferType,
    is_gpu_only: bool,
    opts: &DrawBufferOptions,
    caps: &BufferCapsInfo,
) -> BufferStateConfig {
    let access_pattern = get_gpu_access_pattern(
        is_gpu_only || !caps.draw_buffer_can_be_mapped,
        opts.allow_copying_gpu_only,
    );
    let use_transfer_buffer = !is_gpu_only && !caps.draw_buffer_can_be_mapped;
    let min_alignment = minimum_alignment(ty, use_transfer_buffer, caps);
    let min_blk = min_block_size(ty, min_alignment, opts);
    let max_blk = max_block_size(ty, min_alignment, opts);
    debug_assert!(is_pow2_u32(min_alignment));
    debug_assert!(min_blk <= max_blk);
    BufferStateConfig {
        access_pattern,
        use_transfer_buffer,
        min_alignment,
        min_block_size: min_blk,
        max_block_size: max_blk,
    }
}

/// Computes initial `fRemaining` for `BufferSubAllocator::BufferSubAllocator`.
#[inline]
pub const fn suballoc_initial_remaining(has_buffer: bool, buffer_size: usize, stride: u32) -> u32 {
    if has_buffer && stride > 0 && (stride as usize) <= buffer_size {
        (buffer_size as u32) / stride
    } else {
        0
    }
}

/// Updated `(offset, stride, remaining)` after `BufferSubAllocator::prepForStride`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PrepStrideResult {
    pub offset: u32,
    pub stride: u32,
    pub remaining: u32,
}

/// Exact port of `BufferSubAllocator::prepForStride`.
#[allow(clippy::too_many_arguments)]
pub fn suballoc_prep_for_stride(
    has_buffer: bool,
    buffer_size: usize,
    min_alignment: u32,
    cur_offset: u32,
    cur_stride: u32,
    cur_remaining: u32,
    stride: usize,
    align: usize,
    min_count: usize,
    headroom: usize,
) -> PrepStrideResult {
    debug_assert!(stride > 0 && align > 0);
    if has_buffer {
        if (cur_stride as usize) == stride && (align == 1 || align == stride) {
            debug_assert_eq!((cur_offset as usize) % align, 0);
            debug_assert_eq!((cur_offset as usize) % stride, 0);
            return PrepStrideResult {
                offset: cur_offset,
                stride: cur_stride,
                remaining: cur_remaining,
            };
        }

        let mut align32 = lcm_alignment(align as u32, stride as u32);
        if cur_stride == 0 {
            align32 = lcm_alignment(min_alignment, align32);
        }

        let stride32 = stride as u32;
        let headroom32 = headroom as u32;
        let reserve_for_headroom = headroom32.saturating_sub(stride32);
        let remaining_bytes = (buffer_size as u32) - cur_offset;

        if remaining_bytes >= align32 - 1 + reserve_for_headroom {
            let offset = align_non_pow2_u32(cur_offset, align32);
            debug_assert!((offset + reserve_for_headroom) as usize <= buffer_size);
            let new_remaining = ((buffer_size as u32) - offset - reserve_for_headroom) / stride32;
            if new_remaining > 0 && (new_remaining as usize) >= min_count {
                return PrepStrideResult {
                    offset,
                    stride: stride32,
                    remaining: new_remaining,
                };
            }
            // Note: C++ updates `fStride = stride32` before falling through to `fRemaining = 0`.
            return PrepStrideResult {
                offset: cur_offset,
                stride: stride32,
                remaining: 0,
            };
        }
    }

    PrepStrideResult {
        offset: cur_offset,
        stride: cur_stride,
        remaining: 0,
    }
}

/// Decision for `BufferSubAllocator::reset()`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SubAllocResetAction {
    /// Drop buffer because `fMappingFailed` is true.
    MappingFailed = 0,
    /// Remove from `fUnavailableScratchBuffers` and push to `fUsedBuffers`.
    ReleaseScratch = 1,
    /// Transfer to `fUsedBuffers`, adjusting transfer buffer size to `adjusted_transfer_size`.
    TransferToUsed = 2,
    /// Stash into `state.fAvailableBuffer` (which resets the previous available buffer).
    StashAsAvailable = 3,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SubAllocResetPlan {
    pub action: SubAllocResetAction,
    pub adjusted_transfer_size: u32,
}

/// Exact port of `BufferSubAllocator::reset()` decision tree.
#[allow(clippy::too_many_arguments)]
pub fn plan_suballoc_reset(
    mapping_failed: bool,
    shareable: Shareable,
    same_as_available: bool,
    self_remaining_bytes: u32,
    available_remaining_bytes: u32,
    min_alignment: u32,
    cur_offset: u32,
) -> SubAllocResetPlan {
    if mapping_failed {
        return SubAllocResetPlan {
            action: SubAllocResetAction::MappingFailed,
            adjusted_transfer_size: 0,
        };
    }

    if shareable == Shareable::Scratch {
        return SubAllocResetPlan {
            action: SubAllocResetAction::ReleaseScratch,
            adjusted_transfer_size: 0,
        };
    }

    if same_as_available
        || self_remaining_bytes < available_remaining_bytes
        || self_remaining_bytes < min_alignment
    {
        return SubAllocResetPlan {
            action: SubAllocResetAction::TransferToUsed,
            adjusted_transfer_size: align_to_u32(cur_offset, min_alignment),
        };
    }

    SubAllocResetPlan {
        action: SubAllocResetAction::StashAsAvailable,
        adjusted_transfer_size: 0,
    }
}

/// Result of `compute_next_buffer_size`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BufferGrowthPlan {
    pub buffer_size: u32,
    pub new_last_buffer_size: u32,
}

/// Exact port of buffer growth amortization in `DrawBufferManager::getBuffer`.
pub fn compute_next_buffer_size(
    required_bytes32: u32,
    min_block_size: u32,
    max_block_size: u32,
    last_buffer_size: u32,
) -> BufferGrowthPlan {
    let mut buffer_size = if is_pow2_u32(min_block_size) {
        align_to_u32(required_bytes32, min_block_size)
    } else {
        align_non_pow2_u32(required_bytes32, min_block_size)
    };
    let new_last_buffer_size;
    if buffer_size < max_block_size {
        debug_assert!(u32::MAX / 2 > last_buffer_size);
        buffer_size = buffer_size.max((last_buffer_size * 2).min(max_block_size));
        new_last_buffer_size = buffer_size;
        debug_assert!(buffer_size <= max_block_size);
    } else {
        new_last_buffer_size = max_block_size;
    }
    debug_assert!(buffer_size >= required_bytes32 && buffer_size >= min_block_size);

    BufferGrowthPlan {
        buffer_size,
        new_last_buffer_size,
    }
}

// ============================================================================
// StaticBufferManager (`BufferManager.cpp`)
// ============================================================================

/// Parameters for `StaticBufferManager::getVertexWriter` (ARM b/399631317 count-4 padding).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StaticVertexWriterParams {
    pub size: usize,
    pub aligned_count: usize,
    pub required_alignment: usize,
    pub zero_byte_offset: usize,
    pub zero_byte_count: u32,
}

#[inline]
pub fn static_vertex_writer_params(count: usize, stride: usize) -> StaticVertexWriterParams {
    let size = count * stride;
    let aligned_count = align4_usize(count);
    let zero_byte_count = if aligned_count > count {
        ((aligned_count - count) * stride) as u32
    } else {
        0
    };
    StaticVertexWriterParams {
        size,
        aligned_count,
        required_alignment: stride * 4,
        zero_byte_offset: size,
        zero_byte_count,
    }
}

/// Plan for `StaticBufferManager::prepareStaticData`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StaticPrepPlan {
    pub valid: bool,
    pub align32: u32,
    pub aligned_size32: u32,
    pub new_total_required_bytes: u32,
}

pub fn plan_prepare_static_data(
    min_alignment: u32,
    total_required_bytes: u32,
    required_bytes: usize,
    required_alignment: usize,
    mapping_failed: bool,
) -> StaticPrepPlan {
    let align32 = lcm_alignment(min_alignment, required_alignment as u32);
    let size32 = validate_count_and_stride(required_bytes, 1, 0, align32);
    if size32 == 0 || mapping_failed {
        return StaticPrepPlan {
            valid: false,
            align32,
            aligned_size32: 0,
            new_total_required_bytes: total_required_bytes,
        };
    }

    let aligned_size32 = align_non_pow2_u32(size32, align32);
    let new_total = align_non_pow2_u32(total_required_bytes, align32) + aligned_size32;
    StaticPrepPlan {
        valid: true,
        align32,
        aligned_size32,
        new_total_required_bytes: new_total,
    }
}

/// Computes the next copy target offset and advances the running offset for
/// `StaticBufferManager::BufferState::createAndUpdateBindings`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StaticCopyStep {
    pub aligned_offset: u32,
    pub next_offset: u32,
}

#[inline]
pub fn static_copy_range_step(
    cur_offset: u32,
    min_alignment: u32,
    required_alignment: u32,
    src_size: u32,
) -> StaticCopyStep {
    let alignment = lcm_alignment(min_alignment, required_alignment);
    let aligned_offset = align_non_pow2_u32(cur_offset, alignment);
    debug_assert_eq!(aligned_offset % min_alignment, 0);
    debug_assert_eq!(aligned_offset % required_alignment, 0);
    StaticCopyStep {
        aligned_offset,
        next_offset: aligned_offset + src_size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligner_and_lcm() {
        assert_eq!(lcm_alignment(1, 12), 12);
        assert_eq!(lcm_alignment(4, 12), 12);
        assert_eq!(lcm_alignment(16, 12), 48);
        assert_eq!(lcm_alignment(256, 24), 768);

        assert_eq!(validate_count_and_stride(10, 4, 0, 16), 40);
        assert_eq!(validate_count_and_stride(1, 16, 64, 16), 64);
        assert_eq!(validate_count_and_stride(usize::MAX, 4, 0, 16), 0);
        assert_eq!(validate_count_and_stride(1 << 30, 8, 0, 16), 0);
    }

    #[test]
    fn upload_buffer_manager_state_machine() {
        // First small request -> allocate 64KB reused buffer
        let p0 = plan_upload_bind_info(10, 1, 4, false, 0, 0);
        assert_eq!(p0.action, UploadAllocAction::AllocateReused);
        assert!(!p0.flush_old_reused);
        assert_eq!(p0.alloc_size, UPLOAD_REUSED_BUFFER_SIZE);
        assert_eq!(p0.bind_offset, 0);
        assert_eq!(p0.bind_size, 12);
        assert_eq!(p0.new_reused_offset, 12);

        // Second small request -> reuse existing buffer
        let p1 = plan_upload_bind_info(4, 1, 4, true, UPLOAD_REUSED_BUFFER_SIZE as usize, 12);
        assert_eq!(p1.action, UploadAllocAction::ReuseExisting);
        assert_eq!(p1.bind_offset, 12);
        assert_eq!(p1.bind_size, 4);
        assert_eq!(p1.new_reused_offset, 16);

        // Large request > 64KB -> dedicated buffer
        let p2 = plan_upload_bind_info(
            UPLOAD_REUSED_BUFFER_SIZE as usize + 1,
            1,
            4,
            true,
            UPLOAD_REUSED_BUFFER_SIZE as usize,
            16,
        );
        assert_eq!(p2.action, UploadAllocAction::Dedicated);
        assert_eq!(p2.alloc_size, UPLOAD_REUSED_BUFFER_SIZE + 4);

        // Overflow existing reused buffer -> flush old and allocate new
        let p3 = plan_upload_bind_info(
            32,
            4,
            4,
            true,
            UPLOAD_REUSED_BUFFER_SIZE as usize,
            UPLOAD_REUSED_BUFFER_SIZE - 16,
        );
        assert_eq!(p3.action, UploadAllocAction::AllocateReused);
        assert!(p3.flush_old_reused);
        assert_eq!(p3.bind_offset, 0);
        assert_eq!(p3.new_reused_offset, 32);
    }

    #[test]
    fn suballoc_prep_and_growth() {
        // Fresh buffer of 1024 bytes, stride 12, min_align 16, cur_stride=0 (new binding)
        let r = suballoc_prep_for_stride(true, 1024, 16, 4, 0, 0, 12, 1, 1, 0);
        // LCM(16, 12) = 48 -> offset aligned to 48
        assert_eq!(r.offset, 48);
        assert_eq!(r.stride, 12);
        assert_eq!(r.remaining, (1024 - 48) / 12);

        // Headroom test: stride 16, headroom 64 -> reserve 48
        let r2 = suballoc_prep_for_stride(true, 100, 16, 0, 0, 0, 16, 1, 1, 64);
        assert_eq!(r2.offset, 0);
        assert_eq!(r2.remaining, (100 - 48) / 16);

        // Growth amortization
        let g1 = compute_next_buffer_size(100, 2048, 65536, 0);
        assert_eq!(g1.buffer_size, 2048);
        assert_eq!(g1.new_last_buffer_size, 2048);

        let g2 = compute_next_buffer_size(100, 2048, 65536, g1.new_last_buffer_size);
        assert_eq!(g2.buffer_size, 4096);
        assert_eq!(g2.new_last_buffer_size, 4096);

        let g_big = compute_next_buffer_size(100_000, 2048, 65536, 4096);
        assert_eq!(g_big.buffer_size, 100_352); // aligned to 2048
        assert_eq!(g_big.new_last_buffer_size, 65536);
    }

    #[test]
    fn static_buffer_manager_helpers() {
        let vp = static_vertex_writer_params(5, 16);
        assert_eq!(vp.size, 80);
        assert_eq!(vp.aligned_count, 8);
        assert_eq!(vp.required_alignment, 64);
        assert_eq!(vp.zero_byte_offset, 80);
        assert_eq!(vp.zero_byte_count, 48);

        let prep = plan_prepare_static_data(4, 0, 80, 64, false);
        assert!(prep.valid);
        assert_eq!(prep.align32, 64);
        assert_eq!(prep.aligned_size32, 128);
        assert_eq!(prep.new_total_required_bytes, 128);

        let step = static_copy_range_step(16, 4, 64, 128);
        assert_eq!(step.aligned_offset, 64);
        assert_eq!(step.next_offset, 192);

        assert!(client_mapped_should_post_message(42, 42));
        assert!(!client_mapped_should_post_message(42, 43));
    }
}
