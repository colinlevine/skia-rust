//! C++/Rust FFI exports for Phase 4A Module P4.15 (`skia-rs-ganesh-vk-gpu`).
//!
//! Direct `VulkanInterface::fFunctions` (`PFN_vk*`) execution in Rust for Ganesh Vulkan
//! graphics pipelines, pipeline layouts, descriptor writes, command buffers, command pools,
//! queue submission, pipeline cache, and GPU queries, delegating all pure policy/planning logic
//! to `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_vk_gpu`.

use core::ffi::c_void;
use core::ptr;
use core::slice;
use std::time::Duration;

use crate::gpu_vk_shared::{vk_abi, SkiaRsVkDeviceCtx};
use skia_rs_ganesh_vk_gpu::command_buffer::{self, CmdBufferCachedState, QueuedImageBarrierRange};
use skia_rs_ganesh_vk_gpu::gpu::{
    self, BackendSurfaceImagePlan, BufferImageCopyPlan, BufferTransferBarrierPlan,
    CompileRenderPassPlan, LinearUploadPlan, MutableStateTransitionPlan, OpsRenderPassSetupPlan,
    OptimalUploadMipPlan, XferBarrierPlan,
};
use skia_rs_ganesh_vk_gpu::ops_render_pass::{
    self, AdditionalRenderPassPlan, AttachmentLayoutPlan, IndirectDrawChunk,
    VertexInstanceBindings,
};
use skia_rs_ganesh_vk_gpu::pipeline::{
    self, DynamicBlendConstantsResult, StencilFaceInput, VertexAttribInput,
};
use skia_rs_ganesh_vk_gpu::pipeline_state::{
    self, MsaaLoadDrawParams, RenderTargetUniformVectors,
};
use skia_rs_ganesh_vk_gpu::resource_provider;
use skia_rs_ganesh_vk_gpu::uniform_varying::{self, AlignedOffsetResult};
use skia_rs_ganesh_vk_gpu::vk_constants::{
    IRect, VkRect2DData, VkViewportData, VK_IMAGE_ASPECT_COLOR_BIT,
    VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_INCOMPLETE, VK_NOT_READY,
    VK_PIPELINE_COMPILE_REQUIRED, VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT,
    VK_SUCCESS, VK_TIMEOUT, VK_TRUE, VK_UUID_SIZE,
};
use skia_rs_gpu_vk_shared::interface::VkProcSlot;

// ============================================================================
// Collision-free C ABI types for `skia_rs_ganesh_vk_gpu.h`
// ============================================================================

/// Uniquely named `IRect` for `skia_rs_ganesh_vk_gpu.h` (avoids cross-crate collisions).
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsVkIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<SkiaRsVkIRect> for IRect {
    #[inline]
    fn from(r: SkiaRsVkIRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<IRect> for SkiaRsVkIRect {
    #[inline]
    fn from(r: IRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

/// Uniquely named `BeginRenderPassPlan` (embeds `SkiaRsVkIRect`).
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsVkBeginRenderPassPlan {
    pub first_subpass_uses_secondary_cb: bool,
    pub adjusted_bounds: SkiaRsVkIRect,
    pub should_load_resolve_into_msaa: bool,
}

/// Uniquely named `ReadPixelsPlan` (avoids collision with `skia-rs-ganesh-surface`).
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsVkReadPixelsPlan {
    pub valid: bool,
    pub tight_row_bytes: usize,
    pub trans_buffer_row_bytes: usize,
    pub total_buffer_size: usize,
    pub buffer_row_length: u32,
    pub image_offset_x: i32,
    pub image_offset_y: i32,
    pub image_extent_w: u32,
    pub image_extent_h: u32,
}

/// Local `#[repr(C)]` vertex/instance attribute input (emitted in generated C header).
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsVkVertexAttribInput {
    pub cpu_type: u32,
    pub offset: u32,
}

/// Local `#[repr(C)]` mip clear range output (emitted in generated C header).
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsVkMipLevelRange {
    pub base_mip_level: u32,
    pub level_count: u32,
}

/// Local `#[repr(C)]` mipmap blit step output (emitted in generated C header).
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsVkMipmapBlitStep {
    pub src_mip_level: u32,
    pub dst_mip_level: u32,
    pub src_width: i32,
    pub src_height: i32,
    pub dst_width: i32,
    pub dst_height: i32,
}

/// Full graphics pipeline state descriptor for direct `vkCreateGraphicsPipelines` in Rust.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsVkGraphicsPipelineDesc {
    pub vertex_stride: u32,
    pub instance_stride: u32,
    pub primitive_type: u8,
    pub stencil_disabled: bool,
    pub stencil_is_two_sided: bool,
    pub blend_equation: u8,
    pub blend_src_coeff: u8,
    pub blend_dst_coeff: u8,
    pub blend_writes_color: bool,
    pub is_wireframe: bool,
    pub caps_wireframe_mode: bool,
    pub use_conservative_raster: bool,
    pub supports_cache_control: bool,
    pub num_samples: i32,
    pub subpass: u32,
    pub front_face: StencilFaceInput,
    pub back_face: StencilFaceInput,
}

/// Callback invoked with fetched pipeline cache bytes during `storePipelineCacheData`.
pub type SkiaRsVkCacheDataEmitCb =
    unsafe extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);

const VK_ERROR_INITIALIZATION_FAILED: i32 = -3;
const VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER: u32 = 1;
const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;
const VK_INDEX_TYPE_UINT16: u32 = 0;
const VK_COMMAND_BUFFER_LEVEL_PRIMARY: u32 = 0;
const VK_COMMAND_BUFFER_LEVEL_SECONDARY: u32 = 1;

// ============================================================================
// 1. Direct CommandBuffer & CommandPool (`GrVkCommandBuffer`, `GrVkCommandPool`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_invalidate_state(
    out_viewport: *mut c_void,
    out_scissor: *mut c_void,
    out_blend_constants: *mut f32,
) {
    let inv = CmdBufferCachedState::invalidated();
    if !out_viewport.is_null() {
        ptr::write(
            out_viewport as *mut vk_abi::VkViewport,
            vk_abi::VkViewport {
                x: inv.cached_viewport.x,
                y: inv.cached_viewport.y,
                width: inv.cached_viewport.width,
                height: inv.cached_viewport.height,
                min_depth: inv.cached_viewport.min_depth,
                max_depth: inv.cached_viewport.max_depth,
            },
        );
    }
    if !out_scissor.is_null() {
        ptr::write(
            out_scissor as *mut vk_abi::VkRect2D,
            vk_abi::VkRect2D {
                offset: vk_abi::VkOffset2D {
                    x: inv.cached_scissor.offset_x,
                    y: inv.cached_scissor.offset_y,
                },
                extent: vk_abi::VkExtent2D {
                    width: inv.cached_scissor.extent_width,
                    height: inv.cached_scissor.extent_height,
                },
            },
        );
    }
    if !out_blend_constants.is_null() {
        ptr::copy_nonoverlapping(inv.cached_blend_constant.as_ptr(), out_blend_constants, 4);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_is_valid_subpass_barrier(
    is_image_barrier: bool,
    old_layout: u32,
    new_layout: u32,
    src_queue_family: u32,
    dst_queue_family: u32,
    by_region: bool,
) -> bool {
    command_buffer::is_valid_subpass_barrier(
        is_image_barrier,
        old_layout,
        new_layout,
        src_queue_family,
        dst_queue_family,
        by_region,
    )
}

/// Checks directly against a raw `VkImageMemoryBarrier[]` array whether `candidate` overlaps any
/// queued barrier — eliminating per-barrier C++ repacking into intermediate FFI structs.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_image_barrier_overlaps_raw(
    existing_vk_barriers: *const c_void,
    existing_count: usize,
    candidate_vk_barrier: *const c_void,
) -> bool {
    if existing_count == 0 || existing_vk_barriers.is_null() || candidate_vk_barrier.is_null() {
        return false;
    }
    let existing = slice::from_raw_parts(
        existing_vk_barriers as *const vk_abi::VkImageMemoryBarrier,
        existing_count,
    );
    let cand = &*(candidate_vk_barrier as *const vk_abi::VkImageMemoryBarrier);
    let cand_range = QueuedImageBarrierRange {
        image: cand.image,
        aspect_mask: cand.subresource_range.aspect_mask,
        base_mip_level: cand.subresource_range.base_mip_level,
        level_count: cand.subresource_range.level_count,
        base_array_layer: cand.subresource_range.base_array_layer,
        layer_count: cand.subresource_range.layer_count,
    };
    command_buffer::image_barrier_overlaps_iter(
        existing.iter().map(|b| QueuedImageBarrierRange {
            image: b.image,
            aspect_mask: b.subresource_range.aspect_mask,
            base_mip_level: b.subresource_range.base_mip_level,
            level_count: b.subresource_range.level_count,
            base_array_layer: b.subresource_range.base_array_layer,
            layer_count: b.subresource_range.layer_count,
        }),
        &cand_range,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_pipeline_barrier(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    src_stage: u32,
    dst_stage: u32,
    by_region: bool,
    buf_barriers: *const c_void,
    buf_count: u32,
    img_barriers: *const c_void,
    img_count: u32,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        u32,
        *const c_void,
        u32,
        *const c_void,
        u32,
        *const c_void,
    );
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdPipelineBarrier) {
        let dep_flags = command_buffer::barrier_dependency_flags(by_region);
        f(
            cb,
            src_stage,
            dst_stage,
            dep_flags,
            0,
            ptr::null(),
            buf_count,
            if buf_count > 0 { buf_barriers } else { ptr::null() },
            img_count,
            if img_count > 0 { img_barriers } else { ptr::null() },
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_bind_vertex_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    binding: u32,
    vk_buffer: u64,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const u64, *const u64);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBindVertexBuffers) {
        let offset = 0u64;
        f(cb, binding, 1, &vk_buffer, &offset);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_bind_index_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    vk_buffer: u64,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBindIndexBuffer) {
        f(cb, vk_buffer, 0, VK_INDEX_TYPE_UINT16);
    }
}

/// Fused vertex/instance/index buffer binding for `GrVkOpsRenderPass::onBindBuffers()`.
/// Coalesces vertex + instance into a single 2-binding `vkCmdBindVertexBuffers` when both change
/// and returns a bitmask of newly bound buffers (bit 0 = vertex, bit 1 = instance, bit 2 = index).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_bind_buffers(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    vertex_vk: u64,
    instance_vk: u64,
    index_vk: u64,
    cached_input_0: u64,
    cached_input_1: u64,
    cached_index: u64,
) -> u32 {
    if ctx.is_null() || cb.is_null() {
        return 0;
    }
    let plan = ops_render_pass::plan_cmd_bind_buffers(
        vertex_vk,
        instance_vk,
        index_vk,
        cached_input_0,
        cached_input_1,
        cached_index,
    );
    if plan.bound_mask == 0 {
        return 0;
    }
    let fns = (*ctx).fns;
    if plan.vertex_binding_count > 0 {
        type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const u64, *const u64);
        if let Some(f) = vk_abi::load_fn::<Pfn>(fns, VkProcSlot::CmdBindVertexBuffers) {
            let offsets = [0u64; 2];
            f(
                cb,
                plan.first_vertex_binding,
                plan.vertex_binding_count,
                plan.vertex_buffers.as_ptr(),
                offsets.as_ptr(),
            );
        }
    }
    if plan.bind_index {
        type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u32);
        if let Some(f) = vk_abi::load_fn::<Pfn>(fns, VkProcSlot::CmdBindIndexBuffer) {
            f(cb, index_vk, 0, VK_INDEX_TYPE_UINT16);
        }
    }
    plan.bound_mask
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_clear_attachments(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    num_attachments: u32,
    attachments: *const c_void,
    num_rects: u32,
    clear_rects: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, *const c_void, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdClearAttachments) {
        f(cb, num_attachments, attachments, num_rects, clear_rects);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_bind_descriptor_sets(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    layout: u64,
    first_set: u32,
    set_count: u32,
    descriptor_sets: *const c_void,
    dyn_offset_count: u32,
    dyn_offsets: *const u32,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u64,
        u32,
        u32,
        *const u64,
        u32,
        *const u32,
    );
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBindDescriptorSets) {
        f(
            cb,
            VK_PIPELINE_BIND_POINT_GRAPHICS,
            layout,
            first_set,
            set_count,
            descriptor_sets as *const u64,
            dyn_offset_count,
            dyn_offsets,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_bind_pipeline(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    pipeline: u64,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u64);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBindPipeline) {
        f(cb, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_push_constants(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    layout: u64,
    stage_flags: u32,
    offset: u32,
    size: u32,
    values: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u32, u32, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdPushConstants) {
        f(cb, layout, stage_flags, offset, size, values);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_draw(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    vertex_count: u32,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdDraw) {
        f(cb, vertex_count, instance_count, first_vertex, first_instance);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_draw_indexed(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    vertex_offset: i32,
    first_instance: u32,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, u32, i32, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdDrawIndexed) {
        f(
            cb,
            index_count,
            instance_count,
            first_index,
            vertex_offset,
            first_instance,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_draw_indirect(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    vk_buffer: u64,
    offset: u64,
    draw_count: u32,
    stride: u32,
    is_indexed: bool,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u32, u32);
    let slot = if is_indexed {
        VkProcSlot::CmdDrawIndexedIndirect
    } else {
        VkProcSlot::CmdDrawIndirect
    };
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, slot) {
        f(cb, vk_buffer, offset, draw_count, stride);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_set_viewport(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    first_viewport: u32,
    viewport_count: u32,
    viewports: *const c_void,
    cached_viewport_io: *mut c_void,
) {
    if ctx.is_null() || cb.is_null() || viewports.is_null() || cached_viewport_io.is_null() {
        return;
    }
    let vp = &*(viewports as *const vk_abi::VkViewport);
    let cached = &mut *(cached_viewport_io as *mut vk_abi::VkViewport);
    let a = VkViewportData {
        x: vp.x,
        y: vp.y,
        width: vp.width,
        height: vp.height,
        min_depth: vp.min_depth,
        max_depth: vp.max_depth,
    };
    let b = VkViewportData {
        x: cached.x,
        y: cached.y,
        width: cached.width,
        height: cached.height,
        min_depth: cached.min_depth,
        max_depth: cached.max_depth,
    };
    if !command_buffer::viewport_bits_eq(&a, &b) {
        type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void);
        if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdSetViewport) {
            f(cb, first_viewport, viewport_count, viewports);
        }
        *cached = *vp;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_set_scissor(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    first_scissor: u32,
    scissor_count: u32,
    scissors: *const c_void,
    cached_scissor_io: *mut c_void,
) {
    if ctx.is_null() || cb.is_null() || scissors.is_null() || cached_scissor_io.is_null() {
        return;
    }
    let sc = &*(scissors as *const vk_abi::VkRect2D);
    let cached = &mut *(cached_scissor_io as *mut vk_abi::VkRect2D);
    if sc.offset.x != cached.offset.x
        || sc.offset.y != cached.offset.y
        || sc.extent.width != cached.extent.width
        || sc.extent.height != cached.extent.height
    {
        type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void);
        if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdSetScissor) {
            f(cb, first_scissor, scissor_count, scissors);
        }
        *cached = *sc;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_set_blend_constants(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    blend_constants: *const f32,
    cached_blend_io: *mut f32,
) {
    if ctx.is_null() || cb.is_null() || blend_constants.is_null() || cached_blend_io.is_null() {
        return;
    }
    let a = slice::from_raw_parts(blend_constants, 4);
    let b = slice::from_raw_parts_mut(cached_blend_io, 4);
    if !command_buffer::f32x4_bits_eq(&[a[0], a[1], a[2], a[3]], &[b[0], b[1], b[2], b[3]]) {
        type Pfn = unsafe extern "system" fn(*mut c_void, *const f32);
        if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdSetBlendConstants) {
            f(cb, blend_constants);
        }
        b.copy_from_slice(a);
    }
}

/// Fused per-draw dynamic pipeline state application for `GrVkOpsRenderPass::onBindPipeline()`.
/// Computes `pipeline_bounds` and conditionally emits `vkCmdSetScissor`, `vkCmdSetViewport`, and
/// `vkCmdSetBlendConstants` against the command buffer's cached state in a single FFI call.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_apply_pipeline_dynamic_state(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    rp_bounds: SkiaRsVkIRect,
    draw_left: f32,
    draw_top: f32,
    draw_right: f32,
    draw_bottom: f32,
    dst_read_bounds: SkiaRsVkIRect,
    dims_w: i32,
    dims_h: i32,
    origin: i32,
    set_scissor: bool,
    blend_src_coeff: u8,
    blend_dst_coeff: u8,
    write_swizzle_key: u16,
    blend_const: *const f32,
    cached_viewport_io: *mut c_void,
    cached_scissor_io: *mut c_void,
    cached_blend_io: *mut f32,
    out_pipeline_bounds: *mut SkiaRsVkIRect,
) {
    let pipeline_bounds = ops_render_pass::compute_pipeline_bounds(
        rp_bounds.into(),
        draw_left,
        draw_top,
        draw_right,
        draw_bottom,
        dst_read_bounds.into(),
    );
    if !out_pipeline_bounds.is_null() {
        *out_pipeline_bounds = pipeline_bounds.into();
    }
    if ctx.is_null() || cb.is_null() {
        return;
    }
    let fns = (*ctx).fns;

    if set_scissor && !cached_scissor_io.is_null() {
        let sc = pipeline::compute_dynamic_scissor(dims_w, dims_h, origin, pipeline_bounds);
        let cached = &mut *(cached_scissor_io as *mut vk_abi::VkRect2D);
        if sc.offset_x != cached.offset.x
            || sc.offset_y != cached.offset.y
            || sc.extent_width != cached.extent.width
            || sc.extent_height != cached.extent.height
        {
            let vk_sc = vk_abi::VkRect2D {
                offset: vk_abi::VkOffset2D {
                    x: sc.offset_x,
                    y: sc.offset_y,
                },
                extent: vk_abi::VkExtent2D {
                    width: sc.extent_width,
                    height: sc.extent_height,
                },
            };
            type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void);
            if let Some(f) = vk_abi::load_fn::<Pfn>(fns, VkProcSlot::CmdSetScissor) {
                f(cb, 0, 1, &vk_sc as *const _ as *const c_void);
            }
            *cached = vk_sc;
        }
    }

    if !cached_viewport_io.is_null() {
        let vp = pipeline::compute_dynamic_viewport(dims_w, dims_h);
        let cached = &mut *(cached_viewport_io as *mut vk_abi::VkViewport);
        let cached_data = VkViewportData {
            x: cached.x,
            y: cached.y,
            width: cached.width,
            height: cached.height,
            min_depth: cached.min_depth,
            max_depth: cached.max_depth,
        };
        if !command_buffer::viewport_bits_eq(&vp, &cached_data) {
            let vk_vp = vk_abi::VkViewport {
                x: vp.x,
                y: vp.y,
                width: vp.width,
                height: vp.height,
                min_depth: vp.min_depth,
                max_depth: vp.max_depth,
            };
            type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void);
            if let Some(f) = vk_abi::load_fn::<Pfn>(fns, VkProcSlot::CmdSetViewport) {
                f(cb, 0, 1, &vk_vp as *const _ as *const c_void);
            }
            *cached = vk_vp;
        }
    }

    if !blend_const.is_null() && !cached_blend_io.is_null() {
        let in_c = slice::from_raw_parts(blend_const, 4);
        let bc = pipeline::compute_dynamic_blend_constants(
            blend_src_coeff,
            blend_dst_coeff,
            write_swizzle_key,
            [in_c[0], in_c[1], in_c[2], in_c[3]],
        );
        if bc.should_set {
            let cached = slice::from_raw_parts_mut(cached_blend_io, 4);
            if !command_buffer::f32x4_bits_eq(
                &bc.constants,
                &[cached[0], cached[1], cached[2], cached[3]],
            ) {
                type Pfn = unsafe extern "system" fn(*mut c_void, *const f32);
                if let Some(f) = vk_abi::load_fn::<Pfn>(fns, VkProcSlot::CmdSetBlendConstants) {
                    f(cb, bc.constants.as_ptr());
                }
                cached.copy_from_slice(&bc.constants);
            }
        }
    }
}

/// Fused combined scissor computation + cached `vkCmdSetScissor` for
/// `GrVkOpsRenderPass::onSetScissorRect()`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_set_combined_scissor(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    pipeline_bounds: SkiaRsVkIRect,
    scissor: SkiaRsVkIRect,
    dims_w: i32,
    dims_h: i32,
    origin: i32,
    cached_scissor_io: *mut c_void,
) {
    if ctx.is_null() || cb.is_null() || cached_scissor_io.is_null() {
        return;
    }
    let combined = ops_render_pass::compute_combined_scissor(pipeline_bounds.into(), scissor.into());
    let sc = pipeline::compute_dynamic_scissor(dims_w, dims_h, origin, combined);
    let cached = &mut *(cached_scissor_io as *mut vk_abi::VkRect2D);
    if sc.offset_x != cached.offset.x
        || sc.offset_y != cached.offset.y
        || sc.extent_width != cached.extent.width
        || sc.extent_height != cached.extent.height
    {
        let vk_sc = vk_abi::VkRect2D {
            offset: vk_abi::VkOffset2D {
                x: sc.offset_x,
                y: sc.offset_y,
            },
            extent: vk_abi::VkExtent2D {
                width: sc.extent_width,
                height: sc.extent_height,
            },
        };
        type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void);
        if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdSetScissor) {
            f(cb, 0, 1, &vk_sc as *const _ as *const c_void);
        }
        *cached = vk_sc;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_allocate_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_pool: u64,
    is_secondary: bool,
    out_cb: *mut *mut c_void,
) -> bool {
    if ctx.is_null() || out_cb.is_null() {
        return false;
    }
    let ctx = &*ctx;
    let Some(alloc_fn) = vk_abi::load_fn::<
        unsafe extern "system" fn(
            *mut c_void,
            *const vk_abi::VkCommandBufferAllocateInfo,
            *mut *mut c_void,
        ) -> i32,
    >(ctx.fns, VkProcSlot::AllocateCommandBuffers) else {
        return false;
    };
    let info = vk_abi::VkCommandBufferAllocateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
        p_next: ptr::null(),
        command_pool: cmd_pool,
        level: if is_secondary {
            VK_COMMAND_BUFFER_LEVEL_SECONDARY
        } else {
            VK_COMMAND_BUFFER_LEVEL_PRIMARY
        },
        command_buffer_count: 1,
    };
    let mut cb: *mut c_void = ptr::null_mut();
    let res = alloc_fn(ctx.device, &info, &mut cb);
    vk_abi::check_vk_result(ctx, res, b"AllocateCommandBuffers\0", true);
    if res != VK_SUCCESS {
        return false;
    }
    *out_cb = cb;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_free_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_pool: u64,
    cb: *mut c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    let ctx = &*ctx;
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u32, *const *mut c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>(ctx.fns, VkProcSlot::FreeCommandBuffers) {
        f(ctx.device, cmd_pool, 1, &cb);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_begin_primary(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    let ctx = &*ctx;
    type Pfn = unsafe extern "system" fn(*mut c_void, *const vk_abi::VkCommandBufferBeginInfo) -> i32;
    if let Some(f) = vk_abi::load_fn::<Pfn>(ctx.fns, VkProcSlot::BeginCommandBuffer) {
        let info = vk_abi::VkCommandBufferBeginInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            p_next: ptr::null(),
            flags: command_buffer::primary_cb_begin_usage_flags(),
            p_inheritance_info: ptr::null(),
        };
        let res = f(cb, &info);
        vk_abi::check_vk_result(ctx, res, b"BeginCommandBuffer\0", true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_begin_secondary(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    render_pass: u64,
    framebuffer: u64,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    let ctx = &*ctx;
    type Pfn = unsafe extern "system" fn(*mut c_void, *const vk_abi::VkCommandBufferBeginInfo) -> i32;
    if let Some(f) = vk_abi::load_fn::<Pfn>(ctx.fns, VkProcSlot::BeginCommandBuffer) {
        let inherit = vk_abi::VkCommandBufferInheritanceInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_COMMAND_BUFFER_INHERITANCE_INFO,
            p_next: ptr::null(),
            render_pass,
            subpass: 0,
            framebuffer,
            occlusion_query_enable: 0,
            query_flags: 0,
            pipeline_statistics: 0,
        };
        let info = vk_abi::VkCommandBufferBeginInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            p_next: ptr::null(),
            flags: command_buffer::secondary_cb_begin_usage_flags(),
            p_inheritance_info: &inherit,
        };
        let res = f(cb, &info);
        vk_abi::check_vk_result(ctx, res, b"BeginCommandBuffer\0", true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_end(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    let ctx = &*ctx;
    type Pfn = unsafe extern "system" fn(*mut c_void) -> i32;
    if let Some(f) = vk_abi::load_fn::<Pfn>(ctx.fns, VkProcSlot::EndCommandBuffer) {
        let res = f(cb);
        vk_abi::check_vk_result(ctx, res, b"EndCommandBuffer\0", true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_begin_render_pass(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    render_pass: u64,
    framebuffer: u64,
    bounds: SkiaRsVkIRect,
    clear_value_count: u32,
    clear_values: *const c_void,
    for_secondary_cb: bool,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, *const vk_abi::VkRenderPassBeginInfo, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBeginRenderPass) {
        let area = command_buffer::render_pass_begin_area(bounds.into());
        let info = vk_abi::VkRenderPassBeginInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,
            p_next: ptr::null(),
            render_pass,
            framebuffer,
            render_area: vk_abi::VkRect2D {
                offset: vk_abi::VkOffset2D {
                    x: area.offset_x,
                    y: area.offset_y,
                },
                extent: vk_abi::VkExtent2D {
                    width: area.extent_width,
                    height: area.extent_height,
                },
            },
            clear_value_count,
            p_clear_values: clear_values,
        };
        let contents = command_buffer::subpass_contents(for_secondary_cb);
        f(cb, &info, contents);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_end_render_pass(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdEndRenderPass) {
        f(cb);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_next_subpass(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    for_secondary_cb: bool,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdNextSubpass) {
        f(cb, command_buffer::subpass_contents(for_secondary_cb));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_execute_commands(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    secondary_cb: *mut c_void,
) {
    if ctx.is_null() || cb.is_null() || secondary_cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdExecuteCommands) {
        f(cb, 1, &secondary_cb);
    }
}

/// Full queue submission: creates/resets `fence_io`, builds `VkProtectedSubmitInfo` +
/// `VkFrameBoundaryEXT` + `VkSubmitInfo`, calls `vkQueueSubmit`, and handles error recovery
/// (`vkQueueWaitIdle` + optional 1ms sleep + `vkDestroyFence`) directly in Rust.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_submit_to_queue(
    ctx: *const SkiaRsVkDeviceCtx,
    queue: *mut c_void,
    cb: *mut c_void,
    fence_io: *mut u64,
    wait_sems: *const c_void,
    wait_count: u32,
    signal_sems: *const c_void,
    signal_count: u32,
    is_protected: bool,
    mark_frame_boundary: bool,
    supports_frame_boundary: bool,
    frame_id: u64,
    sleep_after_lost_device_wait: bool,
) -> bool {
    if ctx.is_null() || queue.is_null() || cb.is_null() || fence_io.is_null() {
        return false;
    }
    let ctx = &*ctx;
    if *fence_io == 0 {
        let Some(create_fence) = vk_abi::load_fn::<
            unsafe extern "system" fn(
                *mut c_void,
                *const vk_abi::VkFenceCreateInfo,
                *const c_void,
                *mut u64,
            ) -> i32,
        >(ctx.fns, VkProcSlot::CreateFence) else {
            return false;
        };
        let fence_info = vk_abi::VkFenceCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
        };
        let mut fence = 0u64;
        let res = create_fence(ctx.device, &fence_info, ptr::null(), &mut fence);
        vk_abi::check_vk_result(ctx, res, b"CreateFence\0", true);
        if res != VK_SUCCESS {
            *fence_io = 0;
            return false;
        }
        *fence_io = fence;
    } else if let Some(reset_fences) = vk_abi::load_fn::<
        unsafe extern "system" fn(*mut c_void, u32, *const u64) -> i32,
    >(ctx.fns, VkProcSlot::ResetFences)
    {
        let res = reset_fences(ctx.device, 1, fence_io);
        vk_abi::check_vk_result(ctx, res, b"ResetFences\0", true);
    }

    let Some(queue_submit) = vk_abi::load_fn::<
        unsafe extern "system" fn(*mut c_void, u32, *const vk_abi::VkSubmitInfo, u64) -> i32,
    >(ctx.fns, VkProcSlot::QueueSubmit) else {
        return false;
    };

    let pnext_plan = command_buffer::plan_queue_submit_pnext(
        is_protected,
        mark_frame_boundary,
        supports_frame_boundary,
    );

    let mut p_next: *const c_void = ptr::null();
    let protected_info = vk_abi::VkProtectedSubmitInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PROTECTED_SUBMIT_INFO,
        p_next,
        protected_submit: VK_TRUE,
    };
    if pnext_plan.use_protected_submit {
        p_next = &protected_info as *const _ as *const c_void;
    }

    let frame_boundary = vk_abi::VkFrameBoundaryEXT {
        s_type: vk_abi::VK_STRUCTURE_TYPE_FRAME_BOUNDARY_EXT,
        p_next,
        flags: pnext_plan.frame_boundary_flags,
        frame_id,
        image_count: 0,
        p_images: ptr::null(),
        buffer_count: 0,
        p_buffers: ptr::null(),
        tag_name: 0,
        tag_size: 0,
        p_tag: ptr::null(),
    };
    if pnext_plan.use_frame_boundary {
        p_next = &frame_boundary as *const _ as *const c_void;
    }

    let wait_stages_inline = [pnext_plan.wait_stage_mask; 8];
    let wait_stages_heap: Vec<u32> = if wait_count > 8 {
        vec![pnext_plan.wait_stage_mask; wait_count as usize]
    } else {
        Vec::new()
    };
    let wait_stages_ptr = if wait_count == 0 {
        ptr::null()
    } else if wait_count <= 8 {
        wait_stages_inline.as_ptr()
    } else {
        wait_stages_heap.as_ptr()
    };

    let submit_info = vk_abi::VkSubmitInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SUBMIT_INFO,
        p_next,
        wait_semaphore_count: wait_count,
        p_wait_semaphores: if wait_count > 0 {
            wait_sems as *const u64
        } else {
            ptr::null()
        },
        p_wait_dst_stage_mask: wait_stages_ptr,
        command_buffer_count: 1,
        p_command_buffers: &cb,
        signal_semaphore_count: signal_count,
        p_signal_semaphores: if signal_count > 0 {
            signal_sems as *const u64
        } else {
            ptr::null()
        },
    };

    let submit_result = queue_submit(queue, 1, &submit_info, *fence_io);
    vk_abi::check_vk_result(ctx, submit_result, b"QueueSubmit\0", true);

    let err_plan = command_buffer::plan_submit_result(submit_result, sleep_after_lost_device_wait);
    if !err_plan.succeeded {
        if err_plan.wait_queue_idle {
            if let Some(wait_idle) =
                vk_abi::load_fn::<unsafe extern "system" fn(*mut c_void) -> i32>(
                    ctx.fns,
                    VkProcSlot::QueueWaitIdle,
                )
            {
                let _ = wait_idle(queue);
            }
            if err_plan.sleep_after_wait {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        if err_plan.destroy_fence {
            if let Some(destroy_fence) =
                vk_abi::load_fn::<unsafe extern "system" fn(*mut c_void, u64, *const c_void)>(
                    ctx.fns,
                    VkProcSlot::DestroyFence,
                )
            {
                destroy_fence(ctx.device, *fence_io, ptr::null());
            }
            *fence_io = 0;
        }
        return false;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_force_sync(
    ctx: *const SkiaRsVkDeviceCtx,
    fence: u64,
) -> i32 {
    if fence == 0 {
        return VK_SUCCESS;
    }
    if ctx.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let ctx = &*ctx;
    let Some(wait_fn) = vk_abi::load_fn::<
        unsafe extern "system" fn(*mut c_void, u32, *const u64, u32, u64) -> i32,
    >(ctx.fns, VkProcSlot::WaitForFences) else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };
    let mut result = VK_TIMEOUT;
    while command_buffer::should_retry_wait_for_fences(result) {
        result = wait_fn(ctx.device, 1, &fence, VK_TRUE, u64::MAX);
        if result != VK_SUCCESS && result != VK_TIMEOUT {
            vk_abi::check_vk_result(ctx, result, b"WaitForFences\0", false);
        }
    }
    result
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_fence_finished(
    ctx: *const SkiaRsVkDeviceCtx,
    fence: u64,
    out_vk_err: *mut i32,
) -> u32 {
    if fence == 0 {
        if !out_vk_err.is_null() {
            *out_vk_err = VK_SUCCESS;
        }
        return 0; // Finished
    }
    if ctx.is_null() {
        if !out_vk_err.is_null() {
            *out_vk_err = VK_ERROR_INITIALIZATION_FAILED;
        }
        return 2; // Error
    }
    let ctx = &*ctx;
    let Some(status_fn) =
        vk_abi::load_fn::<unsafe extern "system" fn(*mut c_void, u64) -> i32>(
            ctx.fns,
            VkProcSlot::GetFenceStatus,
        )
    else {
        return 2;
    };
    let err = status_fn(ctx.device, fence);
    if !out_vk_err.is_null() {
        *out_vk_err = err;
    }
    if err == VK_SUCCESS {
        return 0; // Finished
    }
    if err == VK_NOT_READY {
        return 1; // NotReady (normal poll outcome — avoid check_vk_result C++ callback bounce)
    }
    vk_abi::check_vk_result(ctx, err, b"GetFenceStatus\0", false);
    command_buffer::classify_fence_status(err) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_copy_image(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    src_image: u64,
    src_layout: u32,
    dst_image: u64,
    dst_layout: u32,
    region_count: u32,
    regions: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn =
        unsafe extern "system" fn(*mut c_void, u64, u32, u64, u32, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdCopyImage) {
        f(cb, src_image, src_layout, dst_image, dst_layout, region_count, regions);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_blit_image(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    src_image: u64,
    src_layout: u32,
    dst_image: u64,
    dst_layout: u32,
    region_count: u32,
    regions: *const c_void,
    filter: u32,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn =
        unsafe extern "system" fn(*mut c_void, u64, u32, u64, u32, u32, *const c_void, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBlitImage) {
        f(
            cb,
            src_image,
            src_layout,
            dst_image,
            dst_layout,
            region_count,
            regions,
            filter,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_copy_image_to_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    src_image: u64,
    src_layout: u32,
    dst_buffer: u64,
    region_count: u32,
    regions: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u32, u64, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdCopyImageToBuffer) {
        f(cb, src_image, src_layout, dst_buffer, region_count, regions);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_copy_buffer_to_image(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    src_buffer: u64,
    dst_image: u64,
    dst_layout: u32,
    region_count: u32,
    regions: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u32, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdCopyBufferToImage) {
        f(cb, src_buffer, dst_image, dst_layout, region_count, regions);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_fill_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    dst_buffer: u64,
    offset: u64,
    size: u64,
    data: u32,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u64, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdFillBuffer) {
        f(cb, dst_buffer, offset, size, data);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_copy_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    src_buffer: u64,
    dst_buffer: u64,
    region_count: u32,
    regions: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdCopyBuffer) {
        f(cb, src_buffer, dst_buffer, region_count, regions);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_update_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    dst_buffer: u64,
    dst_offset: u64,
    data_size: u64,
    data: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u64, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdUpdateBuffer) {
        f(cb, dst_buffer, dst_offset, data_size, data);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_clear_color_image(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    image: u64,
    layout: u32,
    color: *const c_void,
    range_count: u32,
    ranges: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn =
        unsafe extern "system" fn(*mut c_void, u64, u32, *const c_void, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdClearColorImage) {
        f(cb, image, layout, color, range_count, ranges);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_clear_depth_stencil_image(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    image: u64,
    layout: u32,
    depth_stencil: *const c_void,
    range_count: u32,
    ranges: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn =
        unsafe extern "system" fn(*mut c_void, u64, u32, *const c_void, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdClearDepthStencilImage) {
        f(cb, image, layout, depth_stencil, range_count, ranges);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_resolve_image(
    ctx: *const SkiaRsVkDeviceCtx,
    cb: *mut c_void,
    src_image: u64,
    src_layout: u32,
    dst_image: u64,
    dst_layout: u32,
    region_count: u32,
    regions: *const c_void,
) {
    if ctx.is_null() || cb.is_null() {
        return;
    }
    type Pfn =
        unsafe extern "system" fn(*mut c_void, u64, u32, u64, u32, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdResolveImage) {
        f(cb, src_image, src_layout, dst_image, dst_layout, region_count, regions);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_pool_create(
    ctx: *const SkiaRsVkDeviceCtx,
    is_protected: bool,
    queue_family_index: u32,
    out_pool: *mut u64,
) -> bool {
    if ctx.is_null() || out_pool.is_null() {
        return false;
    }
    let ctx = &*ctx;
    let Some(create_fn) = vk_abi::load_fn::<
        unsafe extern "system" fn(
            *mut c_void,
            *const vk_abi::VkCommandPoolCreateInfo,
            *const c_void,
            *mut u64,
        ) -> i32,
    >(ctx.fns, VkProcSlot::CreateCommandPool) else {
        return false;
    };
    let info = vk_abi::VkCommandPoolCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
        p_next: ptr::null(),
        flags: command_buffer::command_pool_create_flags(is_protected),
        queue_family_index,
    };
    let mut pool = 0u64;
    let res = create_fn(ctx.device, &info, ptr::null(), &mut pool);
    vk_abi::check_vk_result(ctx, res, b"CreateCommandPool\0", true);
    if res != VK_SUCCESS {
        return false;
    }
    *out_pool = pool;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_pool_reset(
    ctx: *const SkiaRsVkDeviceCtx,
    pool: u64,
) -> i32 {
    if ctx.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let ctx = &*ctx;
    let Some(reset_fn) =
        vk_abi::load_fn::<unsafe extern "system" fn(*mut c_void, u64, u32) -> i32>(
            ctx.fns,
            VkProcSlot::ResetCommandPool,
        )
    else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };
    reset_fn(ctx.device, pool, 0)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_pool_should_cache_secondary(
    current_cached: usize,
    max_cached: usize,
) -> bool {
    command_buffer::should_cache_recycled_secondary_cb(current_cached, max_cached)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_validate_push_constants(
    offset: u32,
    size: u32,
) -> bool {
    command_buffer::validate_push_constants_params(offset, size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_validate_update_buffer(
    dst_offset: u64,
    data_size: u64,
) -> bool {
    command_buffer::validate_update_buffer_params(dst_offset, data_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_validate_buffer_copy_region(
    src_offset: u64,
    dst_offset: u64,
    size: u64,
    src_size: u64,
    dst_size: u64,
) -> bool {
    command_buffer::validate_buffer_copy_region(src_offset, dst_offset, size, src_size, dst_size)
}

// ============================================================================
// 2. OpsRenderPass (`GrVkOpsRenderPass.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_load_op_to_vk(load_op: u32) -> u32 {
    ops_render_pass::gr_load_op_to_vk(load_op)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_store_op_to_vk(store_op: u32) -> u32 {
    ops_render_pass::gr_store_op_to_vk(store_op)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_plan_attachment_layouts(
    self_dep_flags: u32,
    with_resolve: bool,
    with_stencil: bool,
    load_from_resolve: u32,
) -> AttachmentLayoutPlan {
    ops_render_pass::plan_attachment_layouts(
        self_dep_flags,
        with_resolve,
        with_stencil,
        load_from_resolve,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_adjust_bounds_to_granularity(
    src_bounds: SkiaRsVkIRect,
    granularity_w: u32,
    granularity_h: u32,
    max_width: i32,
    max_height: i32,
) -> SkiaRsVkIRect {
    ops_render_pass::adjust_bounds_to_granularity(
        src_bounds.into(),
        granularity_w,
        granularity_h,
        max_width,
        max_height,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_plan_begin_render_pass(
    origin: i32,
    surface_w: i32,
    surface_h: i32,
    bounds: SkiaRsVkIRect,
    granularity_w: u32,
    granularity_h: u32,
    has_resolve_attachment: bool,
    must_load_full_image_with_discardable_msaa: bool,
    load_from_resolve: u32,
    has_secondary_cb: bool,
) -> SkiaRsVkBeginRenderPassPlan {
    let p = ops_render_pass::plan_begin_render_pass(
        origin,
        surface_w,
        surface_h,
        bounds.into(),
        granularity_w,
        granularity_h,
        has_resolve_attachment,
        must_load_full_image_with_discardable_msaa,
        load_from_resolve,
        has_secondary_cb,
    );
    SkiaRsVkBeginRenderPassPlan {
        first_subpass_uses_secondary_cb: p.first_subpass_uses_secondary_cb,
        adjusted_bounds: p.adjusted_bounds.into(),
        should_load_resolve_into_msaa: p.should_load_resolve_into_msaa,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_compute_clear_rect(
    origin: i32,
    surface_w: i32,
    surface_h: i32,
    scissor_enabled: bool,
    scissor_rect: SkiaRsVkIRect,
) -> VkRect2DData {
    ops_render_pass::compute_clear_rect(
        origin,
        surface_w,
        surface_h,
        scissor_enabled,
        scissor_rect.into(),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_compute_stencil_clear_value(
    inside_stencil_mask: bool,
    stencil_bit_count: i32,
) -> u32 {
    ops_render_pass::compute_stencil_clear_value(inside_stencil_mask, stencil_bit_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_plan_additional_render_pass(
    with_resolve: bool,
    current_load_from_resolve: u32,
    prev_override: bool,
    prefer_primary: bool,
    must_use_secondary: bool,
) -> AdditionalRenderPassPlan {
    ops_render_pass::plan_additional_render_pass(
        with_resolve,
        current_load_from_resolve,
        prev_override,
        prefer_primary,
        must_use_secondary,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_compute_pipeline_bounds(
    rp_bounds: SkiaRsVkIRect,
    draw_left: f32,
    draw_top: f32,
    draw_right: f32,
    draw_bottom: f32,
    dst_read_bounds: SkiaRsVkIRect,
) -> SkiaRsVkIRect {
    ops_render_pass::compute_pipeline_bounds(
        rp_bounds.into(),
        draw_left,
        draw_top,
        draw_right,
        draw_bottom,
        dst_read_bounds.into(),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_compute_combined_scissor(
    pipeline_bounds: SkiaRsVkIRect,
    scissor: SkiaRsVkIRect,
) -> SkiaRsVkIRect {
    ops_render_pass::compute_combined_scissor(pipeline_bounds.into(), scissor.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_compute_vertex_instance_bindings(
    has_vertex: bool,
    has_instance: bool,
) -> VertexInstanceBindings {
    ops_render_pass::compute_vertex_instance_bindings(has_vertex, has_instance)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_next_indirect_draw_chunk(
    remaining_draws: u32,
    max_draw_count: u32,
    offset: usize,
    stride: usize,
) -> IndirectDrawChunk {
    ops_render_pass::next_indirect_draw_chunk(remaining_draws, max_draw_count, offset, stride)
}

// ============================================================================
// 3. Direct Pipeline, PipelineLayout & Sampler Descriptor Updates
// ============================================================================

/// Builds all `VkPipeline*CreateInfo` structs and directly invokes `vkCreateGraphicsPipelines`
/// (including the 2-pass `VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT` lookup
/// when `supports_cache_control` is true).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_create_graphics_pipeline(
    ctx: *const SkiaRsVkDeviceCtx,
    desc: *const SkiaRsVkGraphicsPipelineDesc,
    vertex_attribs: *const SkiaRsVkVertexAttribInput,
    vertex_count: usize,
    instance_attribs: *const SkiaRsVkVertexAttribInput,
    instance_count: usize,
    shader_stages: *const c_void,
    shader_stage_count: u32,
    compatible_render_pass: u64,
    layout: u64,
    cache: u64,
    out_pipeline: *mut u64,
    out_compile_required: *mut bool,
) -> i32 {
    if ctx.is_null() || desc.is_null() || out_pipeline.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let ctx = &*ctx;
    let desc = &*desc;
    if !out_compile_required.is_null() {
        *out_compile_required = false;
    }

    let va: Vec<VertexAttribInput> = if vertex_count == 0 {
        Vec::new()
    } else if vertex_attribs.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    } else {
        slice::from_raw_parts(vertex_attribs, vertex_count)
            .iter()
            .map(|a| VertexAttribInput {
                cpu_type: a.cpu_type,
                offset: a.offset,
            })
            .collect()
    };
    let ia: Vec<VertexAttribInput> = if instance_count == 0 {
        Vec::new()
    } else if instance_attribs.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    } else {
        slice::from_raw_parts(instance_attribs, instance_count)
            .iter()
            .map(|a| VertexAttribInput {
                cpu_type: a.cpu_type,
                offset: a.offset,
            })
            .collect()
    };

    let Some((planned_bindings, planned_attribs)) =
        pipeline::plan_vertex_input_state(&va, desc.vertex_stride, &ia, desc.instance_stride)
    else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };
    let Some(sample_bits) = pipeline::sample_count_to_vk_bits(desc.num_samples) else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };
    let Some(create_fn) = vk_abi::load_fn::<
        unsafe extern "system" fn(
            *mut c_void,
            u64,
            u32,
            *const vk_abi::VkGraphicsPipelineCreateInfo,
            *const c_void,
            *mut u64,
        ) -> i32,
    >(ctx.fns, VkProcSlot::CreateGraphicsPipelines) else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };

    let binding_descs: Vec<vk_abi::VkVertexInputBindingDescription> = planned_bindings
        .iter()
        .map(|b| vk_abi::VkVertexInputBindingDescription {
            binding: b.binding,
            stride: b.stride,
            input_rate: b.input_rate,
        })
        .collect();
    let attrib_descs: Vec<vk_abi::VkVertexInputAttributeDescription> = planned_attribs
        .iter()
        .map(|a| vk_abi::VkVertexInputAttributeDescription {
            location: a.location,
            binding: a.binding,
            format: a.format,
            offset: a.offset,
        })
        .collect();

    let vertex_input_info = vk_abi::VkPipelineVertexInputStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        vertex_binding_description_count: binding_descs.len() as u32,
        p_vertex_binding_descriptions: if binding_descs.is_empty() {
            ptr::null()
        } else {
            binding_descs.as_ptr()
        },
        vertex_attribute_description_count: attrib_descs.len() as u32,
        p_vertex_attribute_descriptions: if attrib_descs.is_empty() {
            ptr::null()
        } else {
            attrib_descs.as_ptr()
        },
    };

    let input_assembly_info = vk_abi::VkPipelineInputAssemblyStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        topology: pipeline::gr_primitive_type_to_vk_topology(desc.primitive_type).unwrap_or(0),
        primitive_restart_enable: 0,
    };

    let ds = pipeline::plan_depth_stencil_state(
        desc.stencil_disabled,
        desc.stencil_is_two_sided,
        desc.front_face,
        desc.back_face,
    );
    let to_stencil_op = |s: pipeline::PlannedStencilOpState| vk_abi::VkStencilOpState {
        fail_op: s.fail_op,
        pass_op: s.pass_op,
        depth_fail_op: s.depth_fail_op,
        compare_op: s.compare_op,
        compare_mask: s.compare_mask,
        write_mask: s.write_mask,
        reference: s.reference,
    };
    let depth_stencil_info = vk_abi::VkPipelineDepthStencilStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        depth_test_enable: ds.depth_test_enable,
        depth_write_enable: ds.depth_write_enable,
        depth_compare_op: ds.depth_compare_op,
        depth_bounds_test_enable: ds.depth_bounds_test_enable,
        stencil_test_enable: ds.stencil_test_enable,
        front: to_stencil_op(ds.front),
        back: to_stencil_op(ds.back),
        min_depth_bounds: ds.min_depth_bounds,
        max_depth_bounds: ds.max_depth_bounds,
    };

    let viewport_info = vk_abi::VkPipelineViewportStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        viewport_count: 1,
        p_viewports: ptr::null(),
        scissor_count: 1,
        p_scissors: ptr::null(),
    };

    let multisample_info = vk_abi::VkPipelineMultisampleStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        rasterization_samples: sample_bits,
        sample_shading_enable: 0,
        min_sample_shading: 0.0,
        p_sample_mask: ptr::null(),
        alpha_to_coverage_enable: 0,
        alpha_to_one_enable: 0,
    };

    let cb = pipeline::plan_color_blend_state(
        desc.blend_equation,
        desc.blend_src_coeff,
        desc.blend_dst_coeff,
        desc.blend_writes_color,
    );
    let blend_attachment = vk_abi::VkPipelineColorBlendAttachmentState {
        blend_enable: cb.blend_enable,
        src_color_blend_factor: cb.src_color_blend_factor,
        dst_color_blend_factor: cb.dst_color_blend_factor,
        color_blend_op: cb.color_blend_op,
        src_alpha_blend_factor: cb.src_alpha_blend_factor,
        dst_alpha_blend_factor: cb.dst_alpha_blend_factor,
        alpha_blend_op: cb.alpha_blend_op,
        color_write_mask: cb.color_write_mask,
    };
    let color_blend_info = vk_abi::VkPipelineColorBlendStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        logic_op_enable: 0,
        logic_op: 0,
        attachment_count: 1,
        p_attachments: &blend_attachment,
        blend_constants: [0.0; 4],
    };

    let raster = pipeline::plan_raster_state(
        desc.is_wireframe,
        desc.caps_wireframe_mode,
        desc.use_conservative_raster,
    );
    let conservative_info = vk_abi::VkPipelineRasterizationConservativeStateCreateInfoEXT {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_CONSERVATIVE_STATE_CREATE_INFO_EXT,
        p_next: ptr::null(),
        flags: 0,
        conservative_rasterization_mode: raster.conservative_mode,
        extra_primitive_overestimation_size: 0.0,
    };
    let raster_info = vk_abi::VkPipelineRasterizationStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
        p_next: if raster.use_conservative_raster {
            &conservative_info as *const _ as *const c_void
        } else {
            ptr::null()
        },
        flags: 0,
        depth_clamp_enable: 0,
        rasterizer_discard_enable: 0,
        polygon_mode: raster.polygon_mode,
        cull_mode: raster.cull_mode,
        front_face: raster.front_face,
        depth_bias_enable: 0,
        depth_bias_constant_factor: 0.0,
        depth_bias_clamp: 0.0,
        depth_bias_slope_factor: 0.0,
        line_width: raster.line_width,
    };

    let dynamic_info = vk_abi::VkPipelineDynamicStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        dynamic_state_count: pipeline::PIPELINE_DYNAMIC_STATES.len() as u32,
        p_dynamic_states: pipeline::PIPELINE_DYNAMIC_STATES.as_ptr(),
    };

    let mut create_info = vk_abi::VkGraphicsPipelineCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        stage_count: shader_stage_count,
        p_stages: shader_stages,
        p_vertex_input_state: &vertex_input_info,
        p_input_assembly_state: &input_assembly_info,
        p_tessellation_state: ptr::null(),
        p_viewport_state: &viewport_info,
        p_rasterization_state: &raster_info,
        p_multisample_state: &multisample_info,
        p_depth_stencil_state: &depth_stencil_info,
        p_color_blend_state: &color_blend_info,
        p_dynamic_state: &dynamic_info,
        layout,
        render_pass: compatible_render_pass,
        subpass: desc.subpass,
        base_pipeline_handle: 0,
        base_pipeline_index: -1,
    };

    let mut vk_pipeline = 0u64;
    let mut err = VK_PIPELINE_COMPILE_REQUIRED;

    if desc.supports_cache_control {
        create_info.flags |= VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT;
        err = create_fn(ctx.device, cache, 1, &create_info, ptr::null(), &mut vk_pipeline);
        if err != VK_SUCCESS && err != VK_PIPELINE_COMPILE_REQUIRED {
            vk_abi::check_vk_result(ctx, err, b"CreateGraphicsPipelines\0", false);
        }
    }

    if pipeline::needs_compile_pass_after_cache_lookup(err) {
        create_info.flags &= !VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT;
        err = create_fn(ctx.device, cache, 1, &create_info, ptr::null(), &mut vk_pipeline);
        vk_abi::check_vk_result(ctx, err, b"CreateGraphicsPipelines\0", true);
        if err == VK_SUCCESS && !out_compile_required.is_null() {
            *out_compile_required = true;
        }
    }

    *out_pipeline = vk_pipeline;
    err
}

/// Directly creates a `VkPipelineLayout`. If `raw_set_count > 0`, uses that count with zero push
/// constant ranges (used by `GrVkMSAALoadManager`); otherwise plans set count + push constant range
/// via `pipeline_state::plan_pipeline_layout`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_create_pipeline_layout(
    ctx: *const SkiaRsVkDeviceCtx,
    ds_layouts: *const c_void,
    raw_set_count: u32,
    render_pass_barriers: u32,
    use_push_constants: bool,
    current_uniform_offset: u32,
    push_constant_stage_flags: u32,
    out_layout: *mut u64,
) -> bool {
    if ctx.is_null() || ds_layouts.is_null() || out_layout.is_null() {
        return false;
    }
    let ctx = &*ctx;
    let Some(create_fn) = vk_abi::load_fn::<
        unsafe extern "system" fn(
            *mut c_void,
            *const vk_abi::VkPipelineLayoutCreateInfo,
            *const c_void,
            *mut u64,
        ) -> i32,
    >(ctx.fns, VkProcSlot::CreatePipelineLayout) else {
        return false;
    };

    let (set_count, push_range, push_count) = if raw_set_count > 0 {
        (
            raw_set_count,
            vk_abi::VkPushConstantRange {
                stage_flags: 0,
                offset: 0,
                size: 0,
            },
            0u32,
        )
    } else {
        let plan = pipeline_state::plan_pipeline_layout(
            render_pass_barriers,
            use_push_constants,
            current_uniform_offset,
            push_constant_stage_flags,
        );
        (
            plan.set_layout_count,
            vk_abi::VkPushConstantRange {
                stage_flags: plan.push_constant_stage_flags,
                offset: plan.push_constant_offset,
                size: plan.push_constant_size,
            },
            plan.push_constant_range_count,
        )
    };

    let info = vk_abi::VkPipelineLayoutCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        set_layout_count: set_count,
        p_set_layouts: ds_layouts as *const u64,
        push_constant_range_count: push_count,
        p_push_constant_ranges: if push_count > 0 {
            &push_range
        } else {
            ptr::null()
        },
    };
    let mut layout = 0u64;
    let res = create_fn(ctx.device, &info, ptr::null(), &mut layout);
    vk_abi::check_vk_result(ctx, res, b"CreatePipelineLayout\0", true);
    if res != VK_SUCCESS {
        return false;
    }
    *out_layout = layout;
    true
}

/// Batched `vkUpdateDescriptorSets` execution for `GrVkPipelineState::setAndBindTextures()`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_update_descriptor_sets(
    ctx: *const SkiaRsVkDeviceCtx,
    write_count: u32,
    writes: *const c_void,
) {
    if ctx.is_null() || write_count == 0 || writes.is_null() {
        return;
    }
    let ctx = &*ctx;
    type Pfn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const vk_abi::VkWriteDescriptorSet,
        u32,
        *const c_void,
    );
    if let Some(f) = vk_abi::load_fn::<Pfn>(ctx.fns, VkProcSlot::UpdateDescriptorSets) {
        f(
            ctx.device,
            write_count,
            writes as *const vk_abi::VkWriteDescriptorSet,
            0,
            ptr::null(),
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_write_sampler_descriptor_set(
    ctx: *const SkiaRsVkDeviceCtx,
    dst_set: u64,
    dst_binding: u32,
    sampler: u64,
    image_view: u64,
) {
    if ctx.is_null() {
        return;
    }
    let ctx = &*ctx;
    type Pfn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const vk_abi::VkWriteDescriptorSet,
        u32,
        *const c_void,
    );
    if let Some(f) = vk_abi::load_fn::<Pfn>(ctx.fns, VkProcSlot::UpdateDescriptorSets) {
        let img_info = vk_abi::VkDescriptorImageInfo {
            sampler,
            image_view,
            image_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        };
        let write = vk_abi::VkWriteDescriptorSet {
            s_type: vk_abi::VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
            p_next: ptr::null(),
            dst_set,
            dst_binding,
            dst_array_element: 0,
            descriptor_count: 1,
            descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            p_image_info: &img_info,
            p_buffer_info: ptr::null(),
            p_texel_buffer_view: ptr::null(),
        };
        f(ctx.device, 1, &write, 0, ptr::null());
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_dynamic_scissor(
    dims_w: i32,
    dims_h: i32,
    origin: i32,
    scissor_rect: SkiaRsVkIRect,
) -> VkRect2DData {
    pipeline::compute_dynamic_scissor(dims_w, dims_h, origin, scissor_rect.into())
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_dynamic_viewport(
    dims_w: i32,
    dims_h: i32,
) -> VkViewportData {
    pipeline::compute_dynamic_viewport(dims_w, dims_h)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_dynamic_blend_constants(
    src_coeff_code: u8,
    dst_coeff_code: u8,
    swizzle_key: u16,
    blend_const: *const f32,
) -> DynamicBlendConstantsResult {
    if blend_const.is_null() {
        return DynamicBlendConstantsResult {
            should_set: false,
            constants: [0.0; 4],
        };
    }
    let s = slice::from_raw_parts(blend_const, 4);
    pipeline::compute_dynamic_blend_constants(
        src_coeff_code,
        dst_coeff_code,
        swizzle_key,
        [s[0], s[1], s[2], s[3]],
    )
}

// ============================================================================
// 4. UniformHandler, VaryingHandler & PipelineStateDataManager
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_uniform_aligned_offset(
    current_offset: u32,
    type_code: u8,
    array_count: i32,
    layout: u32,
) -> AlignedOffsetResult {
    uniform_varying::compute_aligned_offset(current_offset, type_code, array_count, layout)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_uniform_rt_flip_offset(
    std140_current_offset: u32,
    std430_current_offset: u32,
    use_push_constants: bool,
) -> u32 {
    uniform_varying::compute_rt_flip_offset(
        std140_current_offset,
        std430_current_offset,
        use_push_constants,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_uniform_should_use_push_constants(
    std430_current_offset: u32,
    max_push_constants_size: u32,
) -> bool {
    uniform_varying::should_use_push_constants(std430_current_offset, max_push_constants_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_uniform_name_prefix(
    raw_name: *const u8,
    raw_name_len: usize,
) -> u8 {
    if raw_name.is_null() || raw_name_len == 0 {
        return b'u';
    }
    uniform_varying::uniform_name_prefix(slice::from_raw_parts(raw_name, raw_name_len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_varying_assign_locations(
    types: *const u8,
    array_counts: *const i32,
    count: usize,
    out_locations: *mut u32,
    out_total: *mut u32,
) -> bool {
    if count == 0 {
        if !out_total.is_null() {
            *out_total = 0;
        }
        return true;
    }
    if types.is_null() || array_counts.is_null() || out_locations.is_null() || out_total.is_null() {
        return false;
    }
    let Some((locs, total)) = uniform_varying::assign_varying_locations(
        slice::from_raw_parts(types, count),
        slice::from_raw_parts(array_counts, count),
    ) else {
        return false;
    };
    ptr::copy_nonoverlapping(locs.as_ptr(), out_locations, locs.len());
    *out_total = total;
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_data_mgr_select_layout(use_push_constants: bool) -> u32 {
    uniform_varying::select_uniform_layout(use_push_constants)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_data_mgr_plan_upload(
    uniform_size: u32,
    use_push_constants: bool,
    uniforms_dirty: bool,
) -> u32 {
    uniform_varying::plan_uniform_upload(uniform_size, use_push_constants, uniforms_dirty) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_data_mgr_std430_copy_bytes(
    components_per_element: usize,
    array_count: usize,
) -> usize {
    uniform_varying::std430_packed_copy_bytes(components_per_element, array_count)
}

// ============================================================================
// 5. PipelineState, Builder, Cache & MSAALoadManager
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ps_rt_adjust_and_flip(
    width: i32,
    height: i32,
    origin: i32,
) -> RenderTargetUniformVectors {
    pipeline_state::compute_rt_adjust_and_flip(width, height, origin)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ps_plan_sampler_binding(
    num_samplers: i32,
    has_cached_single_ds: bool,
) -> u32 {
    pipeline_state::plan_sampler_binding(num_samplers, has_cached_single_ds) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_psb_classify_cache_tag(tag: u32) -> u32 {
    pipeline_state::classify_persistent_cache_shader_tag(tag) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_psb_cache_key_length(initial_key_length: usize) -> usize {
    pipeline_state::persistent_shader_cache_key_length(initial_key_length)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_psb_select_store_tag(is_binary: bool) -> u32 {
    pipeline_state::select_cache_store_tag(is_binary)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_psb_compute_subpass(
    override_subpass_for_resolve_load: bool,
    color_load_op: u32,
    will_use_discardable_msaa: bool,
) -> u32 {
    pipeline_state::compute_pipeline_subpass(
        override_subpass_for_resolve_load,
        color_load_op,
        will_use_discardable_msaa,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_psc_override_flags(
    override_subpass_for_resolve_load: bool,
) -> u32 {
    pipeline_state::compute_program_desc_override_flags(override_subpass_for_resolve_load)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_msaa_load_draw_params(
    dst_w: i32,
    dst_h: i32,
    rect: SkiaRsVkIRect,
) -> MsaaLoadDrawParams {
    pipeline_state::compute_msaa_load_draw_params(dst_w, dst_h, rect.into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_msaa_load_vert_sksl(
    out_ptr: *mut *const u8,
    out_len: *mut usize,
) {
    let s = pipeline_state::MSAA_LOAD_VERT_SKSL_EXACT.as_bytes();
    if !out_ptr.is_null() {
        *out_ptr = s.as_ptr();
    }
    if !out_len.is_null() {
        *out_len = s.len();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_msaa_load_frag_sksl(
    out_ptr: *mut *const u8,
    out_len: *mut usize,
) {
    let s = pipeline_state::MSAA_LOAD_FRAG_SKSL_EXACT.as_bytes();
    if !out_ptr.is_null() {
        *out_ptr = s.as_ptr();
    }
    if !out_len.is_null() {
        *out_len = s.len();
    }
}

// ============================================================================
// 6. Direct ResourceProvider (`GrVkResourceProvider.cpp`)
// ============================================================================

/// Validates cached pipeline-cache header (if present) and directly calls `vkCreatePipelineCache`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_rp_create_pipeline_cache(
    ctx: *const SkiaRsVkDeviceCtx,
    cached_data: *const u8,
    cached_len: usize,
    vendor_id: u32,
    device_id: u32,
    uuid: *const u8,
    out_cache: *mut u64,
) -> bool {
    if ctx.is_null() || out_cache.is_null() {
        return false;
    }
    *out_cache = 0;
    let ctx = &*ctx;
    let Some(create_fn) = vk_abi::load_fn::<
        unsafe extern "system" fn(
            *mut c_void,
            *const vk_abi::VkPipelineCacheCreateInfo,
            *const c_void,
            *mut u64,
        ) -> i32,
    >(ctx.fns, VkProcSlot::CreatePipelineCache) else {
        return false;
    };

    let use_cached = if !cached_data.is_null() && cached_len > 0 && !uuid.is_null() {
        let mut uuid_arr = [0u8; VK_UUID_SIZE];
        uuid_arr.copy_from_slice(slice::from_raw_parts(uuid, VK_UUID_SIZE));
        resource_provider::validate_vk_pipeline_cache_header(
            slice::from_raw_parts(cached_data, cached_len),
            vendor_id,
            device_id,
            &uuid_arr,
        )
    } else {
        false
    };

    let info = vk_abi::VkPipelineCacheCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_CACHE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        initial_data_size: if use_cached { cached_len } else { 0 },
        p_initial_data: if use_cached {
            cached_data as *const c_void
        } else {
            ptr::null()
        },
    };
    let mut cache = 0u64;
    let res = create_fn(ctx.device, &info, ptr::null(), &mut cache);
    vk_abi::check_vk_result(ctx, res, b"CreatePipelineCache\0", true);
    if res != VK_SUCCESS {
        *out_cache = 0;
        return false;
    }
    *out_cache = cache;
    true
}

/// Runs the 2-pass `vkGetPipelineCacheData` query + size clamping in Rust and emits the blob via
/// `emit_cb`. Returns `VK_SUCCESS` on success (or `VK_INCOMPLETE` when clamped and still valid),
/// or the failing `VkResult`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_rp_get_pipeline_cache_data(
    ctx: *const SkiaRsVkDeviceCtx,
    cache: u64,
    max_size: usize,
    emit_cb: Option<SkiaRsVkCacheDataEmitCb>,
    emit_ctx: *mut c_void,
) -> i32 {
    if ctx.is_null() || cache == 0 {
        return VK_SUCCESS;
    }
    let ctx = &*ctx;
    let Some(get_fn) = vk_abi::load_fn::<
        unsafe extern "system" fn(*mut c_void, u64, *mut usize, *mut c_void) -> i32,
    >(ctx.fns, VkProcSlot::GetPipelineCacheData) else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };

    let mut data_size = 0usize;
    let res1 = get_fn(ctx.device, cache, &mut data_size, ptr::null_mut());
    vk_abi::check_vk_result(ctx, res1, b"GetPipelineCacheData\0", true);
    if res1 != VK_SUCCESS {
        return res1;
    }

    data_size = resource_provider::clamp_pipeline_cache_store_size(data_size, max_size);
    let mut buf = vec![0u8; data_size];
    let res2 = get_fn(
        ctx.device,
        cache,
        &mut data_size,
        buf.as_mut_ptr() as *mut c_void,
    );
    if res2 != VK_SUCCESS && res2 != VK_INCOMPLETE {
        vk_abi::check_vk_result(ctx, res2, b"GetPipelineCacheData\0", false);
    }
    if !resource_provider::is_pipeline_cache_get_data_ok(res2) {
        return res2;
    }
    if let Some(cb) = emit_cb {
        cb(emit_ctx, buf.as_ptr(), data_size.min(buf.len()));
    }
    VK_SUCCESS
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_rp_compatible_probe_index(
    offset: usize,
    last_returned_index: usize,
    count: usize,
) -> usize {
    resource_provider::compatible_rp_probe_index(offset, last_returned_index, count)
}

// ============================================================================
// 7. Direct GrVkGpu Queries & Policies
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_queue_wait_idle(
    ctx: *const SkiaRsVkDeviceCtx,
    queue: *mut c_void,
) -> i32 {
    if ctx.is_null() || queue.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let ctx = &*ctx;
    let Some(f) = vk_abi::load_fn::<unsafe extern "system" fn(*mut c_void) -> i32>(
        ctx.fns,
        VkProcSlot::QueueWaitIdle,
    ) else {
        return VK_ERROR_INITIALIZATION_FAILED;
    };
    let res = f(queue);
    vk_abi::check_vk_result(ctx, res, b"QueueWaitIdle\0", true);
    res
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_maybe_sleep_after_queue_wait(
    sleep_after_lost_device_wait: bool,
    wait_result: i32,
    is_device_lost: bool,
) {
    if gpu::should_sleep_after_queue_wait(sleep_after_lost_device_wait, wait_result, is_device_lost)
    {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Directly queries `vkGetImageSubresourceLayout` and computes the `LinearUploadPlan`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_plan_linear_upload_with_layout(
    ctx: *const SkiaRsVkDeviceCtx,
    image: u64,
    bpp: usize,
    rect: SkiaRsVkIRect,
    out_row_pitch: *mut u64,
) -> LinearUploadPlan {
    let mut layout = vk_abi::VkSubresourceLayout::default();
    if !ctx.is_null() {
        let ctx = &*ctx;
        type Pfn = unsafe extern "system" fn(
            *mut c_void,
            u64,
            *const vk_abi::VkImageSubresource,
            *mut vk_abi::VkSubresourceLayout,
        );
        if let Some(f) = vk_abi::load_fn::<Pfn>(ctx.fns, VkProcSlot::GetImageSubresourceLayout) {
            let subres = vk_abi::VkImageSubresource {
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                mip_level: 0,
                array_layer: 0,
            };
            f(ctx.device, image, &subres, &mut layout);
        }
    }
    if !out_row_pitch.is_null() {
        *out_row_pitch = layout.row_pitch;
    }
    gpu::plan_linear_upload(bpp, layout.row_pitch, rect.into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_is_testing_only_tex(
    ctx: *const SkiaRsVkDeviceCtx,
    image: u64,
) -> bool {
    if ctx.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, *mut vk_abi::VkMemoryRequirements);
    let mut req = vk_abi::VkMemoryRequirements::default();
    if let Some(f) = vk_abi::load_fn::<Pfn>(ctx.fns, VkProcSlot::GetImageMemoryRequirements) {
        f(ctx.device, image, &mut req);
    }
    gpu::is_testing_only_backend_texture_size(req.size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_is_valid_characterization(
    is_textureable: bool,
    is_mipmapped: bool,
    is_protected: bool,
    vk_rt_supports_input_attachment: bool,
    for_vulkan_secondary_cb: bool,
    caps_supports_protected_content: bool,
) -> bool {
    gpu::is_valid_characterization_for_vulkan(
        is_textureable,
        is_mipmapped,
        is_protected,
        vk_rt_supports_input_attachment,
        for_vulkan_secondary_cb,
        caps_supports_protected_content,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_validate_backend_handles(
    has_instance: bool,
    has_physical_device: bool,
    has_device: bool,
    has_queue: bool,
    has_get_proc: bool,
) -> bool {
    gpu::validate_vulkan_backend_handles(
        has_instance,
        has_physical_device,
        has_device,
        has_queue,
        has_get_proc,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_validate_protected_support(
    is_protected_context: bool,
    caps_supports_protected_content: bool,
) -> bool {
    gpu::validate_protected_context_support(is_protected_context, caps_supports_protected_content)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_ops_rp_setup(
    render_pass_xfer_barriers: u32,
    use_msaa_surface: bool,
    rt_supports_discardable_msaa: bool,
    color_load_op: u32,
    color_store_op: u32,
) -> OpsRenderPassSetupPlan {
    gpu::plan_ops_render_pass_setup(
        render_pass_xfer_barriers,
        use_msaa_surface,
        rt_supports_discardable_msaa,
        color_load_op,
        color_store_op,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_compile_rp(
    render_pass_barriers: u32,
    program_will_use_discardable_msaa: bool,
    color_load_op: u32,
) -> CompileRenderPassPlan {
    gpu::plan_compile_render_pass(
        render_pass_barriers,
        program_will_use_discardable_msaa,
        color_load_op,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_rp_stencil_clear_index(
    has_resolve_attachment: bool,
) -> usize {
    gpu::render_pass_stencil_clear_index(has_resolve_attachment)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_should_skip_empty_submit(
    cb_has_work: bool,
    sync_cpu: bool,
    signal_sem_count: usize,
    wait_sem_count: usize,
) -> bool {
    gpu::should_skip_empty_queue_submit(cb_has_work, sync_cpu, signal_sem_count, wait_sem_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_classify_vk_result(
    vk_result: i32,
    already_device_lost: bool,
) -> u32 {
    gpu::classify_vk_result(vk_result, already_device_lost) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_validate_buffer_access(
    buffer_type: u32,
    access_pattern: u32,
) -> bool {
    gpu::validate_create_buffer_access(buffer_type, access_pattern)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_buffer_transfer_barrier(
    intended_type: u32,
    after: bool,
) -> BufferTransferBarrierPlan {
    gpu::plan_buffer_transfer_barrier(intended_type, after)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_transfer_pixels_to(
    bpp: usize,
    backend_bpp: usize,
    row_bytes_alignment: usize,
    buffer_offset: usize,
    row_bytes: usize,
    rect: SkiaRsVkIRect,
) -> BufferImageCopyPlan {
    gpu::plan_transfer_pixels_to(
        bpp,
        backend_bpp,
        row_bytes_alignment,
        buffer_offset,
        row_bytes,
        rect.into(),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_transfer_pixels_from(
    bpp: usize,
    row_bytes_alignment: usize,
    offset: usize,
    rect: SkiaRsVkIRect,
) -> BufferImageCopyPlan {
    gpu::plan_transfer_pixels_from(bpp, row_bytes_alignment, offset, rect.into())
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_read_pixels(
    bpp: usize,
    format_bytes_per_block: usize,
    row_bytes_alignment: usize,
    rect: SkiaRsVkIRect,
) -> SkiaRsVkReadPixelsPlan {
    let p = gpu::plan_read_pixels(bpp, format_bytes_per_block, row_bytes_alignment, rect.into());
    SkiaRsVkReadPixelsPlan {
        valid: p.valid,
        tight_row_bytes: p.tight_row_bytes,
        trans_buffer_row_bytes: p.trans_buffer_row_bytes,
        total_buffer_size: p.total_buffer_size,
        buffer_row_length: p.buffer_row_length,
        image_offset_x: p.image_offset_x,
        image_offset_y: p.image_offset_y,
        image_extent_w: p.image_extent_w,
        image_extent_h: p.image_extent_h,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_optimal_upload_mip(
    bpp: usize,
    row_alignment: usize,
    current_width: i32,
    current_height: i32,
    slice_offset: usize,
    individual_mip_offset: usize,
) -> OptimalUploadMipPlan {
    gpu::plan_optimal_upload_mip(
        bpp,
        row_alignment,
        current_width,
        current_height,
        slice_offset,
        individual_mip_offset,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_checked_lcm(a: usize, b: usize) -> usize {
    gpu::checked_lcm(a, b).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_compute_total_mip_levels(
    width: i32,
    height: i32,
    mipmapped: bool,
) -> i32 {
    gpu::compute_total_mip_levels(width, height, mipmapped)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_check_image_info(
    has_image: bool,
    has_memory: bool,
    needs_allocation: bool,
    image_layout: u32,
    supports_swapchain: bool,
    current_queue_family: u32,
    sharing_mode: u32,
    graphics_queue_index: u32,
    has_ycbcr: bool,
    supports_ycbcr: bool,
    ycbcr_has_external_format: bool,
    image_usage_flags: u32,
) -> bool {
    gpu::check_image_info(
        has_image,
        has_memory,
        needs_allocation,
        image_layout,
        supports_swapchain,
        current_queue_family,
        sharing_mode,
        graphics_queue_index,
        has_ycbcr,
        supports_ycbcr,
        ycbcr_has_external_format,
        image_usage_flags,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_check_tex_image_info(
    sample_count: u32,
    has_ycbcr_external_format: bool,
    image_tiling: u32,
    format_texturable_optimal: bool,
    format_texturable_linear: bool,
    supports_drm_format_modifiers: bool,
    image_usage_flags: u32,
) -> bool {
    gpu::check_tex_image_info(
        sample_count,
        has_ycbcr_external_format,
        image_tiling,
        format_texturable_optimal,
        format_texturable_linear,
        supports_drm_format_modifiers,
        image_usage_flags,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_check_rt_image_info(
    format_renderable: bool,
    resolve_only: bool,
    image_usage_flags: u32,
) -> bool {
    gpu::check_rt_image_info(format_renderable, resolve_only, image_usage_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_backend_surface_image(
    context_is_protected: bool,
    requested_is_protected: bool,
    texturable: bool,
    renderable: bool,
    format_texturable: bool,
    requested_sample_cnt: i32,
    resolved_rt_sample_cnt: i32,
    width: i32,
    height: i32,
    mipmapped: bool,
) -> BackendSurfaceImagePlan {
    gpu::plan_backend_surface_image(
        context_is_protected,
        requested_is_protected,
        texturable,
        renderable,
        format_texturable,
        requested_sample_cnt,
        resolved_rt_sample_cnt,
        width,
        height,
        mipmapped,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_compute_level_clear_ranges(
    mip_levels: u32,
    level_clear_mask: u32,
    out_ranges: *mut SkiaRsVkMipLevelRange,
    max_ranges: usize,
) -> usize {
    let ranges = gpu::compute_level_clear_ranges(mip_levels, level_clear_mask);
    let n = ranges.len().min(max_ranges);
    if n > 0 && !out_ranges.is_null() {
        let out = slice::from_raw_parts_mut(out_ranges, n);
        for (dst, src) in out.iter_mut().zip(ranges.iter()) {
            *dst = SkiaRsVkMipLevelRange {
                base_mip_level: src.base_mip_level,
                level_count: src.level_count,
            };
        }
    }
    ranges.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_plan_mipmap_steps(
    base_width: i32,
    base_height: i32,
    level_count: u32,
    out_steps: *mut SkiaRsVkMipmapBlitStep,
    max_steps: usize,
) -> usize {
    let steps = gpu::plan_mipmap_generation_steps(base_width, base_height, level_count);
    let n = steps.len().min(max_steps);
    if n > 0 && !out_steps.is_null() {
        let out = slice::from_raw_parts_mut(out_steps, n);
        for (dst, src) in out.iter_mut().zip(steps.iter()) {
            *dst = SkiaRsVkMipmapBlitStep {
                src_mip_level: src.src_mip_level,
                dst_mip_level: src.dst_mip_level,
                src_width: src.src_width,
                src_height: src.src_height,
                dst_width: src.dst_width,
                dst_height: src.dst_height,
            };
        }
    }
    steps.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_select_copy_strategy(
    src_rect: SkiaRsVkIRect,
    dst_rect: SkiaRsVkIRect,
    can_resolve: bool,
    can_copy_image: bool,
    can_blit: bool,
) -> u32 {
    gpu::select_copy_surface_strategy(
        src_rect.into(),
        dst_rect.into(),
        can_resolve,
        can_copy_image,
        can_blit,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_xfer_barrier(barrier_type: u32) -> XferBarrierPlan {
    gpu::plan_xfer_barrier(barrier_type)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_mutable_state_transition(
    current_layout: u32,
    current_queue_family: u32,
    new_layout: u32,
    new_queue_family: u32,
) -> MutableStateTransitionPlan {
    gpu::plan_mutable_state_transition(
        current_layout,
        current_queue_family,
        new_layout,
        new_queue_family,
    )
}
