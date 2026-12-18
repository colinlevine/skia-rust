//! GPU fence/submission queue tracking, semaphore planning, texture/backend surface creation,
//! copy/resolve strategy selection, transfer validation, and compute mipmap generation planning.
//!
//! Covers: `GrD3DGpu.cpp`, `GrD3DDirectContext.cpp`, `GrD3DSemaphore.cpp`.

use std::collections::VecDeque;

use skia_rs_ganesh_d3d_core::caps::{can_copy_as_resolve, can_copy_texture};
use skia_rs_ganesh_d3d_core::types::GrMipmapStatus;

use crate::d3d_constants::{
    CommandListSubmitResult, D3D12_FENCE_FLAG_NONE, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
    D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE, D3D12_RESOURCE_FLAG_NONE,
    D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET,
    D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT, D3D12_TEXTURE_LAYOUT_64KB_STANDARD_SWIZZLE,
    D3D12_TEXTURE_LAYOUT_UNKNOWN, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
};

// ============================================================================
// 1. Semaphore planning (`GrD3DSemaphore.cpp`)
// ============================================================================

/// Planned `ID3D12Device::CreateFence` & initial `GrD3DFenceInfo` values (`GrD3DSemaphore::Make`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemaphoreCreatePlan {
    pub initial_fence_value: u64,
    pub fence_flags: u32,
    pub signal_value: u64,
}

pub const fn plan_semaphore_create() -> SemaphoreCreatePlan {
    SemaphoreCreatePlan {
        initial_fence_value: 0,
        fence_flags: D3D12_FENCE_FLAG_NONE,
        signal_value: 1,
    }
}

// ============================================================================
// 2. GPU Fence & Outstanding Command List Tracker (`GrD3DGpu.cpp`)
// ============================================================================

/// An outstanding submitted direct command list paired with its fence value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutstandingSubmission {
    pub command_list_id: u64,
    pub fence_value: u64,
}

/// Planned actions for `GrD3DGpu::submitDirectCommandList`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubmitDirectActionPlan {
    pub return_value: bool,
    pub mark_pipeline_uniforms_dirty: bool,
    pub signal_fence: bool,
    pub new_fence_value: u64,
    pub enqueue_outstanding: bool,
    pub wait_for_queue: bool,
    pub replace_current_command_list: bool,
    pub check_finished_command_lists: bool,
}

/// Tracks monotonic D3D12 queue fence values and FIFO outstanding command lists.
#[derive(Debug, Clone, Default)]
pub struct GpuSubmissionTracker {
    current_fence_value: u64,
    outstanding: VecDeque<OutstandingSubmission>,
}

impl GpuSubmissionTracker {
    pub const fn new() -> Self {
        Self {
            current_fence_value: 0,
            outstanding: VecDeque::new(),
        }
    }

    pub const fn current_fence_value(&self) -> u64 {
        self.current_fence_value
    }

    pub fn outstanding_len(&self) -> usize {
        self.outstanding.len()
    }

    pub fn newest_outstanding_id(&self) -> Option<u64> {
        self.outstanding.back().map(|s| s.command_list_id)
    }

    /// Returns whether `waitForQueueCompletion` must create an event and block.
    pub const fn needs_wait_for_queue(&self, completed_fence_value: u64) -> bool {
        completed_fence_value < self.current_fence_value
    }

    /// Evaluates the outcome of `GrD3DDirectCommandList::submit` and advances fence tracking.
    pub fn on_command_list_submitted(
        &mut self,
        submit_result: CommandListSubmitResult,
        force_sync: bool,
        command_list_id: u64,
    ) -> SubmitDirectActionPlan {
        match submit_result {
            CommandListSubmitResult::Failure => SubmitDirectActionPlan {
                return_value: false,
                mark_pipeline_uniforms_dirty: false,
                signal_fence: false,
                new_fence_value: self.current_fence_value,
                enqueue_outstanding: false,
                wait_for_queue: false,
                replace_current_command_list: true,
                check_finished_command_lists: false,
            },
            CommandListSubmitResult::NoWork => SubmitDirectActionPlan {
                return_value: true,
                mark_pipeline_uniforms_dirty: false,
                signal_fence: false,
                new_fence_value: self.current_fence_value,
                enqueue_outstanding: false,
                wait_for_queue: force_sync,
                replace_current_command_list: false,
                check_finished_command_lists: force_sync,
            },
            CommandListSubmitResult::Success => {
                self.current_fence_value = self.current_fence_value.saturating_add(1);
                let fence_val = self.current_fence_value;
                self.outstanding.push_back(OutstandingSubmission {
                    command_list_id,
                    fence_value: fence_val,
                });
                SubmitDirectActionPlan {
                    return_value: true,
                    mark_pipeline_uniforms_dirty: true,
                    signal_fence: true,
                    new_fence_value: fence_val,
                    enqueue_outstanding: true,
                    wait_for_queue: force_sync,
                    replace_current_command_list: true,
                    check_finished_command_lists: true,
                }
            }
        }
    }

    /// Pops all front outstanding command lists whose `fence_value <= completed_fence_value`.
    pub fn collect_finished(&mut self, completed_fence_value: u64) -> Vec<u64> {
        let mut finished = Vec::new();
        while let Some(&front) = self.outstanding.front() {
            if front.fence_value <= completed_fence_value {
                self.outstanding.pop_front();
                finished.push(front.command_list_id);
            } else {
                break;
            }
        }
        finished
    }

    /// Drains all outstanding command lists during `destroyResources`.
    pub fn drain_all(&mut self) -> Vec<u64> {
        let mut out = Vec::with_capacity(self.outstanding.len());
        while let Some(s) = self.outstanding.pop_front() {
            out.push(s.command_list_id);
        }
        out
    }
}

// ============================================================================
// 3. Texture & Backend Surface Planning (`GrD3DGpu.cpp`)
// ============================================================================

/// Planned `D3D12_RESOURCE_DESC` + initial state + clear value for texture creation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuTextureDescPlan {
    pub is_valid: bool,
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
    pub has_clear_value: bool,
    pub clear_color: [f32; 4],
}

/// Computes total mip level count matching `SkMipmap::ComputeLevelCount(w, h) + 1` when mipmapped.
pub const fn compute_mipmap_level_count(width: i32, height: i32, mipmapped: bool) -> u32 {
    if !mipmapped {
        return 1;
    }
    if width <= 0 || height <= 0 {
        return 1;
    }
    let max_dim = if width > height { width } else { height } as u32;
    // floor(log2(max_dim)) + 1
    32 - max_dim.leading_zeros()
}

/// Plans `GrD3DGpu::createD3DTexture` resource descriptor.
pub const fn plan_create_d3d_texture(
    width: i32,
    height: i32,
    dxgi_format: u32,
    renderable: bool,
    mip_level_count: i32,
) -> GpuTextureDescPlan {
    let flags = if renderable {
        D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
    } else {
        D3D12_RESOURCE_FLAG_NONE
    };
    GpuTextureDescPlan {
        is_valid: width > 0 && height > 0 && mip_level_count > 0,
        dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        alignment: 0,
        width: if width > 0 { width as u64 } else { 0 },
        height: if height > 0 { height as u32 } else { 0 },
        depth_or_array_size: 1,
        mip_levels: if mip_level_count > 0 {
            mip_level_count as u16
        } else {
            1
        },
        format: dxgi_format,
        sample_count: 1,
        sample_quality: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        flags,
        initial_state: if renderable {
            D3D12_RESOURCE_STATE_RENDER_TARGET
        } else {
            D3D12_RESOURCE_STATE_COPY_DEST
        },
        has_clear_value: false,
        clear_color: [0.0; 4],
    }
}

/// Plans `GrD3DGpu::createTextureResourceForBackendSurface`.
#[allow(clippy::too_many_arguments)]
pub const fn plan_backend_surface_texture(
    dxgi_format: u32,
    width: i32,
    height: i32,
    texturable: bool,
    renderable: bool,
    mipmapped: bool,
    sample_cnt: i32,
    is_protected: bool,
    protected_context: bool,
    is_format_texturable: bool,
    is_format_renderable_1x: bool,
) -> GpuTextureDescPlan {
    let invalid = GpuTextureDescPlan {
        is_valid: false,
        dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        alignment: 0,
        width: 0,
        height: 0,
        depth_or_array_size: 1,
        mip_levels: 1,
        format: dxgi_format,
        sample_count: 1,
        sample_quality: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        flags: D3D12_RESOURCE_FLAG_NONE,
        initial_state: D3D12_RESOURCE_STATE_COPY_DEST,
        has_clear_value: false,
        clear_color: [0.0; 4],
    };

    if protected_context != is_protected {
        return invalid;
    }
    if texturable && !is_format_texturable {
        return invalid;
    }
    if renderable && !is_format_renderable_1x {
        return invalid;
    }
    if width <= 0 || height <= 0 || sample_cnt <= 0 {
        return invalid;
    }

    let num_mip_levels = compute_mipmap_level_count(width, height, mipmapped);
    let flags = if renderable {
        D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
    } else {
        D3D12_RESOURCE_FLAG_NONE
    };
    let initial_state = if renderable {
        D3D12_RESOURCE_STATE_RENDER_TARGET
    } else {
        D3D12_RESOURCE_STATE_COPY_DEST
    };

    GpuTextureDescPlan {
        is_valid: true,
        dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        alignment: 0,
        width: width as u64,
        height: height as u32,
        depth_or_array_size: 1,
        mip_levels: num_mip_levels as u16,
        format: dxgi_format,
        sample_count: sample_cnt as u32,
        sample_quality: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        flags,
        initial_state,
        has_clear_value: renderable,
        clear_color: [0.0, 0.0, 0.0, 0.0],
    }
}

/// Computes `GrMipmapStatus` for newly created textures (`onCreateTexture` / `onCreateCompressedTexture`).
pub const fn compute_new_texture_mipmap_status(
    mip_level_count: i32,
    is_compressed_with_data: bool,
) -> GrMipmapStatus {
    if mip_level_count > 1 {
        if is_compressed_with_data {
            GrMipmapStatus::Valid
        } else {
            GrMipmapStatus::Dirty
        }
    } else {
        GrMipmapStatus::NotAllocated
    }
}

// ============================================================================
// 4. Backend Wrapping, Copy, Transfer & Testing Validation (`GrD3DGpu.cpp`)
// ============================================================================

/// Validates `onWrapBackendTexture` / `onWrapCompressedBackendTexture`.
pub const fn validate_wrap_backend_texture(
    has_resource: bool,
    is_format_texturable: bool,
    sample_count: u32,
    is_protected: bool,
) -> bool {
    has_resource && is_format_texturable && sample_count == 1 && !is_protected
}

/// Validates `onWrapRenderableBackendTexture`.
pub const fn validate_wrap_renderable_backend_texture(
    has_resource: bool,
    is_format_texturable: bool,
    texture_sample_count: u32,
    is_format_renderable: bool,
    is_protected: bool,
) -> bool {
    has_resource
        && is_format_texturable
        && texture_sample_count == 1
        && is_format_renderable
        && !is_protected
}

/// Validates `onWrapBackendRenderTarget`.
pub const fn validate_wrap_backend_render_target(
    has_resource: bool,
    is_format_renderable: bool,
    is_protected: bool,
) -> bool {
    has_resource && is_format_renderable && !is_protected
}

/// Strategy returned for `GrD3DGpu::onCopySurface`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SurfaceCopyStrategy {
    Unsupported = 0,
    Resolve = 1,
    CopyTexture = 2,
}

/// Determines the copy strategy for `GrD3DGpu::onCopySurface`.
#[allow(clippy::too_many_arguments)]
pub const fn plan_copy_surface(
    dst_w: i32,
    dst_h: i32,
    src_w: i32,
    src_h: i32,
    src_protected: bool,
    dst_protected: bool,
    dst_format: u32,
    dst_sample_cnt: i32,
    src_format: u32,
    src_sample_cnt: i32,
) -> SurfaceCopyStrategy {
    if src_w != dst_w || src_h != dst_h {
        return SurfaceCopyStrategy::Unsupported;
    }
    if src_protected && !dst_protected {
        return SurfaceCopyStrategy::Unsupported;
    }
    if can_copy_as_resolve(dst_format, dst_sample_cnt, src_format, src_sample_cnt) {
        return SurfaceCopyStrategy::Resolve;
    }
    if can_copy_texture(dst_format, dst_sample_cnt, src_format, src_sample_cnt) {
        return SurfaceCopyStrategy::CopyTexture;
    }
    SurfaceCopyStrategy::Unsupported
}

/// Checks D3D12 texture transfer buffer offset alignment (`D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT = 512`).
pub const fn is_transfer_offset_aligned(offset: usize) -> bool {
    (offset & (D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT - 1)) == 0
}

/// Checks `GrD3DGpu::isTestingOnlyBackendTexture`.
pub const fn is_testing_only_backend_texture(has_resource: bool, resource_flags: u32) -> bool {
    has_resource && (resource_flags & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE) == 0
}

// ============================================================================
// 5. Compute Mipmap Generation Planning (`GrD3DGpu::onRegenerateMipMapLevels`)
// ============================================================================

/// How `onRegenerateMipMapLevels` obtains a UAV-capable texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum MipmapUavStrategy {
    Unsupported = 0,
    UseOriginalDirect = 1,
    CopyToSameFormatUav = 2,
    AliasBgraToRgbaUav = 3,
}

/// Setup plan for `onRegenerateMipMapLevels`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MipmapGenSetupPlan {
    pub strategy: MipmapUavStrategy,
    pub uav_format: u32,
    pub uav_flags: u32,
    pub uav_layout: u32,
}

/// Plans UAV texture acquisition strategy for `GrD3DGpu::onRegenerateMipMapLevels`.
#[allow(clippy::too_many_arguments)]
pub const fn plan_mipmap_gen_setup(
    original_format: u32,
    original_flags: u32,
    original_layout: u32,
    is_format_texturable: bool,
    mipmap_support: bool,
    is_format_uav: bool,
    standard_swizzle_supported: bool,
) -> MipmapGenSetupPlan {
    let unsupported = MipmapGenSetupPlan {
        strategy: MipmapUavStrategy::Unsupported,
        uav_format: original_format,
        uav_flags: original_flags,
        uav_layout: original_layout,
    };
    if !is_format_texturable || !mipmap_support {
        return unsupported;
    }

    if is_format_uav && (original_flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) != 0 {
        return MipmapGenSetupPlan {
            strategy: MipmapUavStrategy::UseOriginalDirect,
            uav_format: original_format,
            uav_flags: original_flags,
            uav_layout: original_layout,
        };
    }

    let uav_flags = original_flags | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    if is_format_uav {
        return MipmapGenSetupPlan {
            strategy: MipmapUavStrategy::CopyToSameFormatUav,
            uav_format: original_format,
            uav_flags,
            uav_layout: original_layout,
        };
    }

    // BGRA8_UNORM fallback via RGBA8_UNORM aliasing
    if original_format == DXGI_FORMAT_B8G8R8A8_UNORM {
        let uav_layout = if standard_swizzle_supported {
            D3D12_TEXTURE_LAYOUT_64KB_STANDARD_SWIZZLE
        } else {
            original_layout
        };
        return MipmapGenSetupPlan {
            strategy: MipmapUavStrategy::AliasBgraToRgbaUav,
            uav_format: DXGI_FORMAT_R8G8B8A8_UNORM,
            uav_flags,
            uav_layout,
        };
    }

    unsupported
}

/// Per-mip-level compute dispatch parameters for `onRegenerateMipMapLevels`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MipmapLevelStep {
    pub src_mip: u32,
    pub dst_mip: u32,
    pub width: u32,
    pub height: u32,
    pub inverse_width: f32,
    pub inverse_height: f32,
    pub sample_mode: u32,
    pub dispatch_x: u32,
    pub dispatch_y: u32,
}

const fn is_odd_gt_1(x: u32) -> bool {
    x > 1 && (x & 1) != 0
}

/// Computes all per-level dispatch parameters for mip levels `1..level_count`.
pub fn plan_mipmap_level_steps(
    base_width: i32,
    base_height: i32,
    level_count: u32,
) -> Vec<MipmapLevelStep> {
    if level_count <= 1 || base_width <= 0 || base_height <= 0 {
        return Vec::new();
    }
    let mut steps = Vec::with_capacity((level_count - 1) as usize);
    let mut w = base_width as u32;
    let mut h = base_height as u32;

    for dst_mip in 1..level_count {
        let src_mip = dst_mip - 1;
        w = (w / 2).max(1);
        h = (h / 2).max(1);

        let sample_mode = if is_odd_gt_1(w) && is_odd_gt_1(h) {
            1
        } else if is_odd_gt_1(w) {
            2
        } else if is_odd_gt_1(h) {
            3
        } else {
            0
        };

        steps.push(MipmapLevelStep {
            src_mip,
            dst_mip,
            width: w,
            height: h,
            inverse_width: 1.0 / (w as f32),
            inverse_height: 1.0 / (h as f32),
            sample_mode,
            dispatch_x: (w + 7) / 8,
            dispatch_y: (h + 7) / 8,
        });
    }
    steps
}

// ============================================================================
// 6. Subresource Footprint Replication for Clear & Mip Upload (`GrD3DGpu.cpp`)
// ============================================================================

/// Footprint dimensions for upper mip levels in `onClearBackendTexture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClearMipFootprintDims {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}

/// Computes upper mip level dimensions (`1..mip_level_count`) for `onClearBackendTexture`.
pub fn compute_clear_mip_dims(
    base_width: u32,
    base_height: u32,
    mip_level_count: u32,
) -> Vec<ClearMipFootprintDims> {
    if mip_level_count <= 1 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity((mip_level_count - 1) as usize);
    let mut w = base_width;
    let mut h = base_height;
    for _ in 1..mip_level_count {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        out.push(ClearMipFootprintDims {
            width: w,
            height: h,
            depth: 1,
        });
    }
    out
}

/// Per-level dimensions and row byte count for `GrD3DGpu::uploadToTexture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadMipStep {
    pub width: u32,
    pub height: u32,
    pub trim_row_bytes: usize,
}

pub fn plan_upload_mip_steps(
    rect_width: i32,
    rect_height: i32,
    bpp: usize,
    mip_level_count: i32,
) -> Vec<UploadMipStep> {
    if rect_width <= 0 || rect_height <= 0 || mip_level_count <= 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(mip_level_count as usize);
    let mut w = rect_width as u32;
    let mut h = rect_height as u32;
    for _ in 0..mip_level_count {
        out.push(UploadMipStep {
            width: w,
            height: h,
            trim_row_bytes: (w as usize).saturating_mul(bpp),
        });
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    out
}
