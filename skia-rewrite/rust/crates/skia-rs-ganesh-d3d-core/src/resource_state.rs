//! Resource state transition planning, buffer/texture/attachment descriptor planning,
//! MSAA/render-target sizing & memory calculation, and D3D12MA allocation planning.
//!
//! Covers: `GrD3DTextureResource.cpp`, `GrD3DAttachment.cpp`, `GrD3DBuffer.cpp`,
//! `GrD3DTexture.cpp`, `GrD3DTextureRenderTarget.cpp`, `GrD3DAMDMemoryAllocator.cpp`.

use crate::types::{
    BufferMapType, GrAccessPattern, GrGpuBufferType, GrMipmapStatus,
    D3D12MA_ALLOCATOR_FLAG_SINGLETHREADED, D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_READBACK,
    D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
    D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
    D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_DEPTH_WRITE,
    D3D12_RESOURCE_STATE_GENERIC_READ, D3D12_RESOURCE_STATE_PRESENT,
    D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_DEST,
    D3D12_TEXTURE_LAYOUT_ROW_MAJOR, D3D12_TEXTURE_LAYOUT_UNKNOWN, DXGI_FORMAT_UNKNOWN,
    DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
};

// ============================================================================
// Resource state transition planning
// ============================================================================

/// Result of planning a texture or buffer `D3D12_RESOURCE_TRANSITION_BARRIER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceTransitionPlan {
    pub needs_barrier: bool,
    pub state_before: u32,
    pub state_after: u32,
    pub subresource: u32,
}

/// Plans a `GrD3DTextureResource::setResourceState` transition.
pub const fn plan_texture_state_transition(
    current_state: u32,
    new_state: u32,
    subresource: u32,
) -> ResourceTransitionPlan {
    if new_state == current_state {
        ResourceTransitionPlan {
            needs_barrier: false,
            state_before: current_state,
            state_after: current_state,
            subresource,
        }
    } else {
        ResourceTransitionPlan {
            needs_barrier: true,
            state_before: current_state,
            state_after: new_state,
            subresource,
        }
    }
}

/// Plans a `GrD3DTextureResource::prepareForPresent` transition.
pub const fn plan_prepare_for_present(current_state: u32) -> ResourceTransitionPlan {
    plan_texture_state_transition(
        current_state,
        D3D12_RESOURCE_STATE_PRESENT,
        D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
    )
}

/// Plans a `GrD3DBuffer::setResourceState` transition.
///
/// Preserves upstream Skia's exact check: if `current_state == GENERIC_READ` (upload heap),
/// the state cannot transition because `GENERIC_READ` encompasses all read states.
pub const fn plan_buffer_state_transition(
    current_state: u32,
    new_state: u32,
) -> ResourceTransitionPlan {
    if new_state == current_state
        || (current_state == D3D12_RESOURCE_STATE_GENERIC_READ && (new_state | current_state) != 0)
    {
        ResourceTransitionPlan {
            needs_barrier: false,
            state_before: current_state,
            state_after: current_state,
            subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
        }
    } else {
        ResourceTransitionPlan {
            needs_barrier: true,
            state_before: current_state,
            state_after: new_state,
            subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
        }
    }
}

// ============================================================================
// Buffer creation, mapping, and validation (`GrD3DBuffer.cpp`)
// ============================================================================

/// Planned `D3D12_HEAP_TYPE`, initial `D3D12_RESOURCE_STATES`, and `D3D12_RESOURCE_DESC` fields
/// for `GrD3DBuffer::Make`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferCreationPlan {
    pub heap_type: u32,
    pub initial_state: u32,
    pub dimension: u32,
    pub alignment: u64,
    pub width: u64,
    pub height: u32,
    pub depth_or_array_size: u16,
    pub mip_levels: u16,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub layout: u32,
    pub flags: u32,
}

/// Plans D3D12 buffer creation parameters (`make_d3d_buffer` in `GrD3DBuffer.cpp`).
pub const fn plan_buffer_creation(
    size: u64,
    intended_type: GrGpuBufferType,
    access_pattern: GrAccessPattern,
) -> BufferCreationPlan {
    let (heap_type, initial_state) = match access_pattern {
        GrAccessPattern::Static => (D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COPY_DEST),
        GrAccessPattern::Dynamic | GrAccessPattern::Stream => {
            if matches!(intended_type, GrGpuBufferType::XferGpuToCpu) {
                (D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST)
            } else {
                (D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ)
            }
        }
    };

    BufferCreationPlan {
        heap_type,
        initial_state,
        dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        alignment: 0,
        width: size,
        height: 1,
        depth_or_array_size: 1,
        mip_levels: 1,
        format: DXGI_FORMAT_UNKNOWN,
        sample_count: 1,
        sample_quality: 0,
        layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        flags: D3D12_RESOURCE_FLAG_NONE,
    }
}

/// Planned mapping or unmapping behavior for `GrD3DBuffer::internalMap` / `internalUnmap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferMapPlan {
    pub allow_operation: bool,
    pub use_staging: bool,
    pub range_begin: usize,
    pub range_end: usize,
}

/// Plans `GrD3DBuffer::internalMap`.
pub const fn plan_buffer_map(
    access_pattern: GrAccessPattern,
    map_type: BufferMapType,
    offset: usize,
    size: usize,
) -> BufferMapPlan {
    if matches!(access_pattern, GrAccessPattern::Static) {
        if matches!(map_type, BufferMapType::Read) {
            return BufferMapPlan {
                allow_operation: false,
                use_staging: false,
                range_begin: 0,
                range_end: 0,
            };
        }
        return BufferMapPlan {
            allow_operation: true,
            use_staging: true,
            range_begin: offset,
            range_end: offset.saturating_add(size),
        };
    }

    // D3D12_RANGE passed to Map indicates portion that may be read; empty range for write-only.
    let range_end = match map_type {
        BufferMapType::Read => offset.saturating_add(size),
        BufferMapType::WriteDiscard => offset,
    };
    BufferMapPlan {
        allow_operation: true,
        use_staging: false,
        range_begin: offset,
        range_end,
    }
}

/// Plans `GrD3DBuffer::internalUnmap`.
pub const fn plan_buffer_unmap(
    access_pattern: GrAccessPattern,
    map_type: BufferMapType,
    offset: usize,
    size: usize,
) -> BufferMapPlan {
    if matches!(access_pattern, GrAccessPattern::Static) {
        return BufferMapPlan {
            allow_operation: !matches!(map_type, BufferMapType::Read),
            use_staging: true,
            range_begin: offset,
            range_end: offset.saturating_add(size),
        };
    }

    // D3D12_RANGE passed to Unmap indicates portion that was written; empty range for read-only.
    let range_end = match map_type {
        BufferMapType::WriteDiscard => offset.saturating_add(size),
        BufferMapType::Read => offset,
    };
    BufferMapPlan {
        allow_operation: true,
        use_staging: false,
        range_begin: offset,
        range_end,
    }
}

/// Matches `GrD3DBuffer::validate()`.
pub const fn is_valid_d3d_buffer_type(intended_type: GrGpuBufferType) -> bool {
    matches!(
        intended_type,
        GrGpuBufferType::Vertex
            | GrGpuBufferType::Index
            | GrGpuBufferType::DrawIndirect
            | GrGpuBufferType::XferCpuToGpu
            | GrGpuBufferType::XferGpuToCpu
    )
}

// ============================================================================
// Texture / Stencil / MSAA / TextureRenderTarget descriptor planning
// ============================================================================

/// Planned `D3D12_RESOURCE_DESC` + `D3D12_CLEAR_VALUE` + initial state for 2D textures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Texture2dCreationPlan {
    pub dimension: u32,
    pub alignment: u64,
    pub width: u64,
    pub height: u32,
    pub depth_or_array_size: u16,
    pub mip_levels: u16,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub layout: u32,
    pub flags: u32,
    pub initial_state: u32,
    pub clear_color: [f32; 4],
    pub clear_depth: f32,
    pub clear_stencil: u8,
}

/// Validates `GrD3DTextureResource::InitTextureResourceInfo` preconditions.
pub const fn validate_texture_resource_init(
    width: u64,
    height: u32,
    mip_levels: u16,
    is_protected: bool,
) -> bool {
    if width == 0 || height == 0 {
        return false;
    }
    if is_protected {
        return false;
    }
    mip_levels > 0
}

/// Plans `GrD3DAttachment::MakeStencil`.
pub const fn plan_stencil_attachment(
    width: i32,
    height: i32,
    sample_cnt: i32,
    format: u32,
) -> Texture2dCreationPlan {
    Texture2dCreationPlan {
        dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        alignment: 0,
        width: if width > 0 { width as u64 } else { 0 },
        height: if height > 0 { height as u32 } else { 0 },
        depth_or_array_size: 1,
        mip_levels: 1,
        format,
        sample_count: if sample_cnt > 0 { sample_cnt as u32 } else { 1 },
        sample_quality: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
        initial_state: D3D12_RESOURCE_STATE_DEPTH_WRITE,
        clear_color: [0.0; 4],
        clear_depth: 0.0,
        clear_stencil: 0,
    }
}

/// Plans `GrD3DTextureResource::CreateMSAA`.
pub const fn plan_msaa_texture(
    width: i32,
    height: i32,
    sample_cnt: i32,
    format: u32,
    clear_color: [f32; 4],
) -> Texture2dCreationPlan {
    Texture2dCreationPlan {
        dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        alignment: 0,
        width: if width > 0 { width as u64 } else { 0 },
        height: if height > 0 { height as u32 } else { 0 },
        depth_or_array_size: 1,
        mip_levels: 1,
        format,
        sample_count: if sample_cnt > 0 { sample_cnt as u32 } else { 1 },
        sample_quality: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        initial_state: D3D12_RESOURCE_STATE_RENDER_TARGET,
        clear_color,
        clear_depth: 0.0,
        clear_stencil: 0,
    }
}

/// Plans `GrD3DTextureRenderTarget::MakeNewTextureRenderTarget`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextureRenderTargetPlan {
    pub initial_state: u32,
    pub needs_msaa: bool,
    pub mipmap_status: GrMipmapStatus,
    pub clear_color: [f32; 4],
    pub msaa_clear_color: [f32; 4],
}

pub const fn plan_new_texture_render_target(
    sample_cnt: i32,
    mipmap_status: GrMipmapStatus,
) -> TextureRenderTargetPlan {
    let needs_msaa = sample_cnt > 1;
    let initial_state = if needs_msaa {
        D3D12_RESOURCE_STATE_RESOLVE_DEST
    } else {
        D3D12_RESOURCE_STATE_RENDER_TARGET
    };
    TextureRenderTargetPlan {
        initial_state,
        needs_msaa,
        mipmap_status,
        clear_color: [0.0, 0.0, 0.0, 0.0],
        // Created MSAA surface is assumed to be used for masks, so clear to transparent black.
        msaa_clear_color: [0.0, 0.0, 0.0, 0.0],
    }
}

/// Plans `GrD3DTextureRenderTarget::MakeWrappedTextureRenderTarget`.
pub const fn plan_wrapped_texture_render_target(
    level_count: u32,
    sample_cnt: i32,
) -> TextureRenderTargetPlan {
    let mipmap_status = if level_count > 1 {
        GrMipmapStatus::Dirty
    } else {
        GrMipmapStatus::NotAllocated
    };
    TextureRenderTargetPlan {
        initial_state: D3D12_RESOURCE_STATE_RENDER_TARGET,
        needs_msaa: sample_cnt > 1,
        mipmap_status,
        clear_color: [0.0, 0.0, 0.0, 0.0],
        // For wrapped MSAA surface we assume clear to white.
        msaa_clear_color: [1.0, 1.0, 1.0, 1.0],
    }
}

/// Plans `GrD3DTexture::MakeWrappedTexture` mipmap status.
pub const fn plan_wrapped_texture_mipmap_status(level_count: u32) -> GrMipmapStatus {
    if level_count > 1 {
        GrMipmapStatus::Valid
    } else {
        GrMipmapStatus::NotAllocated
    }
}

/// Computes the effective color sample count for `GrD3DTextureRenderTarget::onGpuMemorySize`.
pub const fn compute_texture_rt_memory_samples(num_samples: i32) -> i32 {
    if num_samples > 1 {
        num_samples + 1
    } else {
        num_samples
    }
}

// ============================================================================
// AMD D3D12MemoryAllocator configuration (`GrD3DAMDMemoryAllocator.cpp`)
// ============================================================================

/// Returns default `D3D12MA::ALLOCATOR_DESC::Flags` (`ALLOCATOR_FLAG_SINGLETHREADED`).
pub const fn d3d12ma_default_allocator_flags() -> u32 {
    D3D12MA_ALLOCATOR_FLAG_SINGLETHREADED
}

/// Returns default `D3D12MA::ALLOCATION_DESC::Flags` (0).
pub const fn d3d12ma_default_allocation_flags() -> u32 {
    0
}
