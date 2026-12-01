//! C++/Rust FFI exports for Phase 4A Module P4.15 (`skia-rs-ganesh-vk-gpu`).
//!
//! Thin `extern "C"` wrappers delegating all Ganesh Vulkan command buffer, render pass,
//! graphics pipeline, uniform/varying layout, MSAA load, resource provider, and GPU logic
//! to `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_vk_gpu`.

use core::ptr;
use core::slice;

use skia_rs_ganesh_vk_gpu::command_buffer::{
    self, CmdBufferCachedState, QueueSubmitPNextPlan, QueuedImageBarrierRange, SubmitErrorPlan,
};
use skia_rs_ganesh_vk_gpu::gpu::{
    self, BackendSurfaceImagePlan, BufferImageCopyPlan, BufferTransferBarrierPlan,
    CompileRenderPassPlan, LinearUploadPlan, MipLevelRange, MipmapBlitStep,
    MutableStateTransitionPlan, OpsRenderPassSetupPlan, OptimalUploadMipPlan, ReadPixelsPlan,
    XferBarrierPlan,
};
use skia_rs_ganesh_vk_gpu::ops_render_pass::{
    self, AdditionalRenderPassPlan, AttachmentLayoutPlan, BeginRenderPassPlan, IndirectDrawChunk,
    VertexInstanceBindings,
};
use skia_rs_ganesh_vk_gpu::pipeline::{
    self, ColorBlendStatePlan, DepthStencilStatePlan, DynamicBlendConstantsResult,
    PlannedVertexAttrib, PlannedVertexBinding, RasterStatePlan, StencilFaceInput,
    VertexAttribInput,
};
use skia_rs_ganesh_vk_gpu::pipeline_state::{
    self, MsaaLoadDrawParams, PipelineLayoutPlan, RenderTargetUniformVectors,
};
use skia_rs_ganesh_vk_gpu::resource_provider;
use skia_rs_ganesh_vk_gpu::uniform_varying::{self, AlignedOffsetResult};
use skia_rs_ganesh_vk_gpu::vk_constants::{IRect, VkRect2DData, VkViewportData, VK_UUID_SIZE};

// ============================================================================
// 1. CommandBuffer & CommandPool (`GrVkCommandBuffer.cpp`, `GrVkCommandPool.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_cached_state_invalidated() -> CmdBufferCachedState {
    CmdBufferCachedState::invalidated()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_viewport_bits_eq(
    a: *const VkViewportData,
    b: *const VkViewportData,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    command_buffer::viewport_bits_eq(&*a, &*b)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_blend_constants_bits_eq(
    a: *const f32,
    b: *const f32,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    let sa = slice::from_raw_parts(a, 4);
    let sb = slice::from_raw_parts(b, 4);
    command_buffer::f32x4_bits_eq(
        &[sa[0], sa[1], sa[2], sa[3]],
        &[sb[0], sb[1], sb[2], sb[3]],
    )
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_cmd_image_barrier_overlaps_batch(
    existing: *const QueuedImageBarrierRange,
    existing_count: usize,
    candidate: *const QueuedImageBarrierRange,
) -> bool {
    if candidate.is_null() || (existing_count > 0 && existing.is_null()) {
        return false;
    }
    let slice = if existing_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(existing, existing_count)
    };
    command_buffer::image_barrier_overlaps_batch(slice, &*candidate)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_barrier_dependency_flags(
    barriers_by_region: bool,
) -> u32 {
    command_buffer::barrier_dependency_flags(barriers_by_region)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_classify_fence_status(vk_result: i32) -> u32 {
    command_buffer::classify_fence_status(vk_result) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_should_retry_wait_for_fences(vk_result: i32) -> bool {
    command_buffer::should_retry_wait_for_fences(vk_result)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_plan_submit_result(
    submit_result: i32,
    sleep_after_lost_device_wait: bool,
) -> SubmitErrorPlan {
    command_buffer::plan_submit_result(submit_result, sleep_after_lost_device_wait)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_plan_queue_submit_pnext(
    is_protected: bool,
    mark_frame_boundary: bool,
    supports_frame_boundary: bool,
) -> QueueSubmitPNextPlan {
    command_buffer::plan_queue_submit_pnext(
        is_protected,
        mark_frame_boundary,
        supports_frame_boundary,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_pool_create_flags(is_protected: bool) -> u32 {
    command_buffer::command_pool_create_flags(is_protected)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_pool_should_cache_secondary(
    current_cached: usize,
    max_cached: usize,
) -> bool {
    command_buffer::should_cache_recycled_secondary_cb(current_cached, max_cached)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_subpass_contents(for_secondary_cb: bool) -> u32 {
    command_buffer::subpass_contents(for_secondary_cb)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_primary_begin_flags() -> u32 {
    command_buffer::primary_cb_begin_usage_flags()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_secondary_begin_flags() -> u32 {
    command_buffer::secondary_cb_begin_usage_flags()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_cmd_render_pass_begin_area(bounds: IRect) -> VkRect2DData {
    command_buffer::render_pass_begin_area(bounds)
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
    src_bounds: IRect,
    granularity_w: u32,
    granularity_h: u32,
    max_width: i32,
    max_height: i32,
) -> IRect {
    ops_render_pass::adjust_bounds_to_granularity(
        src_bounds,
        granularity_w,
        granularity_h,
        max_width,
        max_height,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_plan_begin_render_pass(
    origin: i32,
    surface_w: i32,
    surface_h: i32,
    bounds: IRect,
    granularity_w: u32,
    granularity_h: u32,
    has_resolve_attachment: bool,
    must_load_full_image_with_discardable_msaa: bool,
    load_from_resolve: u32,
    has_secondary_cb: bool,
) -> BeginRenderPassPlan {
    ops_render_pass::plan_begin_render_pass(
        origin,
        surface_w,
        surface_h,
        bounds,
        granularity_w,
        granularity_h,
        has_resolve_attachment,
        must_load_full_image_with_discardable_msaa,
        load_from_resolve,
        has_secondary_cb,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_compute_clear_rect(
    origin: i32,
    surface_w: i32,
    surface_h: i32,
    scissor_enabled: bool,
    scissor_rect: IRect,
) -> VkRect2DData {
    ops_render_pass::compute_clear_rect(origin, surface_w, surface_h, scissor_enabled, scissor_rect)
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
    rp_bounds: IRect,
    draw_left: f32,
    draw_top: f32,
    draw_right: f32,
    draw_bottom: f32,
    dst_read_bounds: IRect,
) -> IRect {
    ops_render_pass::compute_pipeline_bounds(
        rp_bounds,
        draw_left,
        draw_top,
        draw_right,
        draw_bottom,
        dst_read_bounds,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_ops_compute_combined_scissor(
    pipeline_bounds: IRect,
    scissor: IRect,
) -> IRect {
    ops_render_pass::compute_combined_scissor(pipeline_bounds, scissor)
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
// 3. Pipeline (`GrVkPipeline.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_plan_vertex_input(
    vertex_attribs: *const VertexAttribInput,
    vertex_count: usize,
    vertex_stride: u32,
    instance_attribs: *const VertexAttribInput,
    instance_count: usize,
    instance_stride: u32,
    out_bindings: *mut PlannedVertexBinding,
    out_binding_count: *mut u32,
    out_attribs: *mut PlannedVertexAttrib,
) -> bool {
    if out_binding_count.is_null() {
        return false;
    }
    let va = if vertex_count == 0 {
        &[]
    } else if vertex_attribs.is_null() {
        return false;
    } else {
        slice::from_raw_parts(vertex_attribs, vertex_count)
    };
    let ia = if instance_count == 0 {
        &[]
    } else if instance_attribs.is_null() {
        return false;
    } else {
        slice::from_raw_parts(instance_attribs, instance_count)
    };

    let Some((bindings, attribs)) =
        pipeline::plan_vertex_input_state(va, vertex_stride, ia, instance_stride)
    else {
        return false;
    };

    *out_binding_count = bindings.len() as u32;
    if !bindings.is_empty() && !out_bindings.is_null() {
        ptr::copy_nonoverlapping(bindings.as_ptr(), out_bindings, bindings.len());
    }
    if !attribs.is_empty() && !out_attribs.is_null() {
        ptr::copy_nonoverlapping(attribs.as_ptr(), out_attribs, attribs.len());
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_primitive_topology(prim_type: u8) -> u32 {
    pipeline::gr_primitive_type_to_vk_topology(prim_type).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_plan_depth_stencil(
    stencil_disabled: bool,
    is_two_sided: bool,
    front_face: StencilFaceInput,
    back_face: StencilFaceInput,
) -> DepthStencilStatePlan {
    pipeline::plan_depth_stencil_state(stencil_disabled, is_two_sided, front_face, back_face)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_plan_color_blend(
    equation_code: u8,
    src_coeff_code: u8,
    dst_coeff_code: u8,
    writes_color: bool,
) -> ColorBlendStatePlan {
    pipeline::plan_color_blend_state(equation_code, src_coeff_code, dst_coeff_code, writes_color)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_plan_raster(
    is_wireframe: bool,
    caps_wireframe_mode: bool,
    use_conservative_raster: bool,
) -> RasterStatePlan {
    pipeline::plan_raster_state(is_wireframe, caps_wireframe_mode, use_conservative_raster)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_sample_count_bits(num_samples: i32) -> u32 {
    pipeline::sample_count_to_vk_bits(num_samples).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_dynamic_states(out_states: *mut u32) -> u32 {
    if !out_states.is_null() {
        ptr::copy_nonoverlapping(
            pipeline::PIPELINE_DYNAMIC_STATES.as_ptr(),
            out_states,
            pipeline::PIPELINE_DYNAMIC_STATES.len(),
        );
    }
    pipeline::PIPELINE_DYNAMIC_STATES.len() as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_dynamic_scissor(
    dims_w: i32,
    dims_h: i32,
    origin: i32,
    scissor_rect: IRect,
) -> VkRect2DData {
    pipeline::compute_dynamic_scissor(dims_w, dims_h, origin, scissor_rect)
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

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_pipeline_needs_compile_after_cache(
    first_pass_err: i32,
) -> bool {
    pipeline::needs_compile_pass_after_cache_lookup(first_pass_err)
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
    let bytes = slice::from_raw_parts(raw_name, raw_name_len);
    uniform_varying::uniform_name_prefix(bytes)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_varying_location_size(type_code: u8) -> i32 {
    uniform_varying::sksl_type_to_location_size(type_code).unwrap_or(-1)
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
    let t = slice::from_raw_parts(types, count);
    let a = slice::from_raw_parts(array_counts, count);
    let Some((locs, total)) = uniform_varying::assign_varying_locations(t, a) else {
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
pub extern "C" fn skia_rs_ganesh_vk_gpu_psb_plan_pipeline_layout(
    render_pass_barriers: u32,
    use_push_constants: bool,
    current_uniform_offset: u32,
    push_constant_stage_flags: u32,
) -> PipelineLayoutPlan {
    pipeline_state::plan_pipeline_layout(
        render_pass_barriers,
        use_push_constants,
        current_uniform_offset,
        push_constant_stage_flags,
    )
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
    rect: IRect,
) -> MsaaLoadDrawParams {
    pipeline_state::compute_msaa_load_draw_params(dst_w, dst_h, rect)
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
// 6. ResourceProvider (`GrVkResourceProvider.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_rp_validate_pipeline_cache_header(
    data: *const u8,
    data_len: usize,
    vendor_id: u32,
    device_id: u32,
    uuid: *const u8,
) -> bool {
    if data.is_null() || uuid.is_null() {
        return false;
    }
    let blob = slice::from_raw_parts(data, data_len);
    let uuid_slice = slice::from_raw_parts(uuid, VK_UUID_SIZE);
    let mut uuid_arr = [0u8; VK_UUID_SIZE];
    uuid_arr.copy_from_slice(uuid_slice);
    resource_provider::validate_vk_pipeline_cache_header(blob, vendor_id, device_id, &uuid_arr)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_rp_clamp_pipeline_cache_size(
    driver_size: usize,
    max_size: usize,
) -> usize {
    resource_provider::clamp_pipeline_cache_store_size(driver_size, max_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_rp_pipeline_cache_read_ok(vk_result: i32) -> bool {
    resource_provider::is_pipeline_cache_get_data_ok(vk_result)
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
// 7. ContextThreadSafeProxy, DirectContext & GrVkGpu
// ============================================================================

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
pub extern "C" fn skia_rs_ganesh_vk_gpu_should_sleep_after_queue_wait(
    sleep_after_lost_device_wait: bool,
    wait_result: i32,
    is_device_lost: bool,
) -> bool {
    gpu::should_sleep_after_queue_wait(sleep_after_lost_device_wait, wait_result, is_device_lost)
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
    rect: IRect,
) -> BufferImageCopyPlan {
    gpu::plan_transfer_pixels_to(
        bpp,
        backend_bpp,
        row_bytes_alignment,
        buffer_offset,
        row_bytes,
        rect,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_transfer_pixels_from(
    bpp: usize,
    row_bytes_alignment: usize,
    offset: usize,
    rect: IRect,
) -> BufferImageCopyPlan {
    gpu::plan_transfer_pixels_from(bpp, row_bytes_alignment, offset, rect)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_read_pixels(
    bpp: usize,
    format_bytes_per_block: usize,
    row_bytes_alignment: usize,
    rect: IRect,
) -> ReadPixelsPlan {
    gpu::plan_read_pixels(bpp, format_bytes_per_block, row_bytes_alignment, rect)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_plan_linear_upload(
    bpp: usize,
    row_pitch: u64,
    rect: IRect,
) -> LinearUploadPlan {
    gpu::plan_linear_upload(bpp, row_pitch, rect)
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
    out_ranges: *mut MipLevelRange,
    max_ranges: usize,
) -> usize {
    let ranges = gpu::compute_level_clear_ranges(mip_levels, level_clear_mask);
    let n = ranges.len().min(max_ranges);
    if n > 0 && !out_ranges.is_null() {
        ptr::copy_nonoverlapping(ranges.as_ptr(), out_ranges, n);
    }
    ranges.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_gpu_plan_mipmap_steps(
    base_width: i32,
    base_height: i32,
    level_count: u32,
    out_steps: *mut MipmapBlitStep,
    max_steps: usize,
) -> usize {
    let steps = gpu::plan_mipmap_generation_steps(base_width, base_height, level_count);
    let n = steps.len().min(max_steps);
    if n > 0 && !out_steps.is_null() {
        ptr::copy_nonoverlapping(steps.as_ptr(), out_steps, n);
    }
    steps.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_select_copy_strategy(
    src_rect: IRect,
    dst_rect: IRect,
    can_resolve: bool,
    can_copy_image: bool,
    can_blit: bool,
) -> u32 {
    gpu::select_copy_surface_strategy(src_rect, dst_rect, can_resolve, can_copy_image, can_blit)
        as u32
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

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_gpu_is_testing_only_tex_size(mem_req_size: u64) -> bool {
    gpu::is_testing_only_backend_texture_size(mem_req_size)
}
