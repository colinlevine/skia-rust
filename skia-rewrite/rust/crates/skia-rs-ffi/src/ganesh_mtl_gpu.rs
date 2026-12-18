//! C++/Objective-C++ FFI bindings for `skia-rs-ganesh-mtl-gpu` (`P6B.11`):
//! - `GrMtlCommandBuffer`, `GrMtlDirectContext`, `GrMtlGpu`, `GrMtlOpsRenderPass`
//! - `GrMtlPipelineState`, `GrMtlPipelineStateBuilder`, `GrMtlPipelineStateDataManager`
//! - `GrMtlRenderTarget`, `GrMtlResourceProvider`, `GrMtlTrampoline`
//! - `GrMtlUniformHandler`, `GrMtlVaryingHandler`
//! - `SkSurface_GaneshMtl`
//!
//! `unsafe` is strictly confined to this FFI boundary; all logic executes in
//! `#![forbid(unsafe_code)]` Rust inside `skia-rs-ganesh-mtl-gpu`.

use std::ffi::{c_char, CStr};
use std::slice;

use skia_rs_ganesh_mtl_gpu::{
    command_buffer::{self, AttachmentCompatInput, CommandBufferState},
    gpu_exec,
    ops_render_pass::{self, GrLoadOp, GrPrimitiveType, GrStoreOp, IRect},
    pipeline_data::{self, UniformSetKind},
    pipeline_state::{self, GrBlendCoeff, GrBlendEquation, GrVertexAttribType},
    render_target,
    resource_provider::{self, PipelineStateCacheTracker},
    surface,
    uniform_handler::{self, SkSLType},
    varying_handler,
};

// ============================================================================
// 1. Command Buffer (`GrMtlCommandBuffer.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuAttachmentCompatInput {
    pub first_texture_id: u64,
    pub second_texture_id: u64,
    pub first_resolve_texture_id: u64,
    pub second_resolve_texture_id: u64,
    pub first_store_action: u32,
    pub second_store_action: u32,
    pub second_load_action: u32,
    pub second_doesnt_sample_first: bool,
    pub avail_macos_10_12_ios_10: bool,
}

impl From<GaneshMtlGpuAttachmentCompatInput> for AttachmentCompatInput {
    fn from(v: GaneshMtlGpuAttachmentCompatInput) -> Self {
        Self {
            first_texture_id: v.first_texture_id,
            second_texture_id: v.second_texture_id,
            first_resolve_texture_id: v.first_resolve_texture_id,
            second_resolve_texture_id: v.second_resolve_texture_id,
            first_store_action: v.first_store_action,
            second_store_action: v.second_store_action,
            second_load_action: v.second_load_action,
            second_doesnt_sample_first: v.second_doesnt_sample_first,
            avail_macos_10_12_ios_10: v.avail_macos_10_12_ios_10,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuCommitPlan {
    pub can_commit: bool,
    pub end_active_encoders: bool,
    pub wait_until_completed: bool,
    pub wait_until_scheduled: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_attachments_compatible(
    input: *const GaneshMtlGpuAttachmentCompatInput,
) -> bool {
    if input.is_null() {
        return false;
    }
    command_buffer::attachments_compatible((*input).into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_can_reuse_render_encoder(
    has_previous_desc: bool,
    color: *const GaneshMtlGpuAttachmentCompatInput,
    stencil: *const GaneshMtlGpuAttachmentCompatInput,
) -> bool {
    if color.is_null() || stencil.is_null() {
        return false;
    }
    command_buffer::can_reuse_render_encoder(
        has_previous_desc,
        (*color).into(),
        (*stencil).into(),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_commit(
    mtl_status: u32,
    wait_until_completed: bool,
    ios_wait_until_scheduled: bool,
) -> GaneshMtlGpuCommitPlan {
    let mut state = CommandBufferState::new();
    let plan = state.plan_commit(mtl_status, wait_until_completed, ios_wait_until_scheduled);
    GaneshMtlGpuCommitPlan {
        can_commit: plan.can_commit,
        end_active_encoders: plan.end_active_encoders,
        wait_until_completed: plan.wait_until_completed,
        wait_until_scheduled: plan.wait_until_scheduled,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_commit_succeeded(post_commit_status: u32) -> bool {
    CommandBufferState::commit_succeeded(post_commit_status)
}

// ============================================================================
// 2. Uniform Handler (`GrMtlUniformHandler.mm`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_sksl_alignment_mask(sksl_type: u8) -> u32 {
    match SkSLType::from_u8(sksl_type).and_then(uniform_handler::sksl_type_to_alignment_mask) {
        Some(mask) => mask,
        None => u32::MAX,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_sksl_mtl_size(sksl_type: u8) -> u32 {
    SkSLType::from_u8(sksl_type)
        .and_then(uniform_handler::sksl_type_to_mtl_size)
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_ubo_aligned_offset(
    current_offset: *mut u32,
    max_alignment: *mut u32,
    sksl_type: u8,
    array_count: i32,
    out_offset: *mut u32,
) -> bool {
    if current_offset.is_null() || max_alignment.is_null() || out_offset.is_null() {
        return false;
    }
    let Some(ty) = SkSLType::from_u8(sksl_type) else {
        return false;
    };
    let mut cur = *current_offset;
    let mut max_align = *max_alignment;
    match uniform_handler::get_ubo_aligned_offset(&mut cur, &mut max_align, ty, array_count) {
        Some(offset) => {
            *current_offset = cur;
            *max_alignment = max_align;
            *out_offset = offset;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_ubo_buffer_size(
    offset: u32,
    max_alignment_mask: u32,
) -> u32 {
    uniform_handler::compute_ubo_buffer_size(offset, max_alignment_mask)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_uniform_name_prefix(
    name: *const c_char,
    no_mangle_prefix: *const c_char,
) -> c_char {
    if name.is_null() {
        return b'u' as c_char;
    }
    let name_str = CStr::from_ptr(name).to_string_lossy();
    let prefix_str = if no_mangle_prefix.is_null() {
        std::borrow::Cow::Borrowed("")
    } else {
        CStr::from_ptr(no_mangle_prefix).to_string_lossy()
    };
    uniform_handler::uniform_name_prefix(name_str.as_ref(), prefix_str.as_ref()) as c_char
}

// ============================================================================
// 3. Varying Handler (`GrMtlVaryingHandler.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuVaryingPlan {
    pub valid: bool,
    pub location_count: i32,
    pub component_count: i32,
    pub invalid_index: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_plan_varyings(
    sksl_types: *const u8,
    count: usize,
) -> GaneshMtlGpuVaryingPlan {
    if count == 0 {
        return GaneshMtlGpuVaryingPlan {
            valid: true,
            location_count: 0,
            component_count: 0,
            invalid_index: -1,
        };
    }
    if sksl_types.is_null() {
        return GaneshMtlGpuVaryingPlan {
            valid: false,
            location_count: 0,
            component_count: 0,
            invalid_index: 0,
        };
    }
    let raw = slice::from_raw_parts(sksl_types, count);
    let mut parsed = Vec::with_capacity(count);
    for (idx, &v) in raw.iter().enumerate() {
        match SkSLType::from_u8(v) {
            Some(ty) => parsed.push(ty),
            None => {
                return GaneshMtlGpuVaryingPlan {
                    valid: false,
                    location_count: idx as i32,
                    component_count: 0,
                    invalid_index: idx as i32,
                };
            }
        }
    }
    let res = varying_handler::plan_varyings(&parsed);
    GaneshMtlGpuVaryingPlan {
        valid: res.valid,
        location_count: res.location_count,
        component_count: res.component_count,
        invalid_index: res.invalid_index,
    }
}

// ============================================================================
// 4. Pipeline State Data Manager (`GrMtlPipelineStateDataManager.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuUniformUploadPlan {
    pub mode: u32,
    pub binding_index: u32,
    pub size: u32,
    pub clear_dirty_flag: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_validate_uniform_set(
    kind: u32,
    sksl_type: u8,
    array_count: i32,
    declared_array_count: i32,
) -> bool {
    let Some(k) = UniformSetKind::from_u32(kind) else {
        return false;
    };
    let Some(ty) = SkSLType::from_u8(sksl_type) else {
        return false;
    };
    pipeline_data::validate_uniform_set(k, ty, array_count, declared_array_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_uniform_set_scalar_count(
    kind: u32,
    array_count: i32,
) -> i32 {
    match UniformSetKind::from_u32(kind) {
        Some(k) => k.scalar_count(array_count),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_uniform_upload(
    uniform_size: u32,
    uniforms_dirty: bool,
    max_push_constants_size: u32,
    avail_set_bytes: bool,
) -> GaneshMtlGpuUniformUploadPlan {
    let p = pipeline_data::plan_uniform_upload(
        uniform_size,
        uniforms_dirty,
        max_push_constants_size,
        avail_set_bytes,
    );
    GaneshMtlGpuUniformUploadPlan {
        mode: p.mode as u32,
        binding_index: p.binding_index,
        size: p.size,
        clear_dirty_flag: p.clear_dirty_flag,
    }
}

// ============================================================================
// 5. Pipeline State & Builder (`GrMtlPipelineState.mm`, `GrMtlPipelineStateBuilder.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuVertexBindingPlan {
    pub vertex_binding: u32,
    pub instance_binding: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuColorAttachmentPlan {
    pub pixel_format: u32,
    pub blending_enabled: bool,
    pub source_rgb_blend_factor: u32,
    pub destination_rgb_blend_factor: u32,
    pub rgb_blend_operation: u32,
    pub source_alpha_blend_factor: u32,
    pub destination_alpha_blend_factor: u32,
    pub alpha_blend_operation: u32,
    pub writes_color: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuScissorRectPlan {
    pub x: u64,
    pub y: u64,
    pub width: u64,
    pub height: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuRtStateUpdatePlan {
    pub needs_update: bool,
    pub flip_rt_adjust: bool,
    pub flip_rt_flip: bool,
    pub rt_adjust_0: f32,
    pub rt_adjust_1: f32,
    pub rt_adjust_2: f32,
    pub rt_adjust_3: f32,
    pub rt_flip_0: f32,
    pub rt_flip_1: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuStencilRefPlan {
    pub action: u32,
    pub front_ref: u32,
    pub back_ref: u32,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_attribute_type_to_mtl_format(
    attrib_type: u32,
    avail_macos_10_13_ios_11: bool,
) -> u32 {
    match GrVertexAttribType::from_u32(attrib_type) {
        Some(ty) => pipeline_state::attribute_type_to_mtl_format(ty, avail_macos_10_13_ios_11) as u32,
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_vertex_bindings(
    has_vertex_attributes: bool,
    has_instance_attributes: bool,
) -> GaneshMtlGpuVertexBindingPlan {
    let p = pipeline_state::plan_vertex_bindings(has_vertex_attributes, has_instance_attributes);
    GaneshMtlGpuVertexBindingPlan {
        vertex_binding: p.vertex_binding,
        instance_binding: p.instance_binding,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_color_attachment(
    pixel_format: u32,
    equation: u8,
    src_coeff: u8,
    dst_coeff: u8,
    writes_color: bool,
    avail_macos_10_12_ios_11: bool,
) -> GaneshMtlGpuColorAttachmentPlan {
    let eq = GrBlendEquation::from_u8(equation).unwrap_or(GrBlendEquation::Add);
    let src = GrBlendCoeff::from_u8(src_coeff).unwrap_or(GrBlendCoeff::Illegal);
    let dst = GrBlendCoeff::from_u8(dst_coeff).unwrap_or(GrBlendCoeff::Illegal);
    let p = pipeline_state::plan_color_attachment(
        pixel_format,
        eq,
        src,
        dst,
        writes_color,
        avail_macos_10_12_ios_11,
    );
    GaneshMtlGpuColorAttachmentPlan {
        pixel_format: p.pixel_format,
        blending_enabled: p.blending_enabled,
        source_rgb_blend_factor: p.source_rgb_blend_factor as u32,
        destination_rgb_blend_factor: p.destination_rgb_blend_factor as u32,
        rgb_blend_operation: p.rgb_blend_operation as u32,
        source_alpha_blend_factor: p.source_alpha_blend_factor as u32,
        destination_alpha_blend_factor: p.destination_alpha_blend_factor as u32,
        alpha_blend_operation: p.alpha_blend_operation as u32,
        writes_color: p.writes_color,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_classify_shader_cache_tag(tag: u32) -> u32 {
    pipeline_state::classify_shader_cache_tag(tag) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_debug_label_prefix_len(
    description: *const c_char,
    len: usize,
) -> usize {
    if description.is_null() || len == 0 {
        return 0;
    }
    let bytes = slice::from_raw_parts(description as *const u8, len);
    let text = String::from_utf8_lossy(bytes);
    pipeline_state::debug_label_prefix_len(text.as_ref())
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_compute_scissor_rect(
    rt_width: i32,
    rt_height: i32,
    is_top_left: bool,
    scissor_left: i32,
    scissor_top: i32,
    scissor_right: i32,
    scissor_bottom: i32,
) -> GaneshMtlGpuScissorRectPlan {
    let s = pipeline_state::compute_dynamic_scissor_rect(
        rt_width,
        rt_height,
        is_top_left,
        scissor_left,
        scissor_top,
        scissor_right,
        scissor_bottom,
    );
    GaneshMtlGpuScissorRectPlan {
        x: s.x,
        y: s.y,
        width: s.width,
        height: s.height,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_rt_state_update(
    prev_width: i32,
    prev_height: i32,
    prev_origin: i32,
    width: i32,
    height: i32,
    origin: i32,
) -> GaneshMtlGpuRtStateUpdatePlan {
    let p = pipeline_state::plan_rt_state_update(
        prev_width,
        prev_height,
        prev_origin,
        width,
        height,
        origin,
    );
    GaneshMtlGpuRtStateUpdatePlan {
        needs_update: p.needs_update,
        flip_rt_adjust: p.flip_rt_adjust,
        flip_rt_flip: p.flip_rt_flip,
        rt_adjust_0: p.rt_adjust[0],
        rt_adjust_1: p.rt_adjust[1],
        rt_adjust_2: p.rt_adjust[2],
        rt_adjust_3: p.rt_adjust[3],
        rt_flip_0: p.rt_flip[0],
        rt_flip_1: p.rt_flip[1],
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_stencil_reference(
    is_disabled: bool,
    is_two_sided: bool,
    avail_two_sided: bool,
    single_ref: u32,
    front_ref: u32,
    back_ref: u32,
) -> GaneshMtlGpuStencilRefPlan {
    let p = pipeline_state::plan_stencil_reference(
        is_disabled,
        is_two_sided,
        avail_two_sided,
        single_ref,
        front_ref,
        back_ref,
    );
    GaneshMtlGpuStencilRefPlan {
        action: p.action as u32,
        front_ref: p.front_ref,
        back_ref: p.back_ref,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_doesnt_sample_attachment(
    attachment_tex_id: u64,
    attachment_resolve_tex_id: u64,
    bound_texture_ids: *const u64,
    count: usize,
) -> bool {
    if count == 0 || bound_texture_ids.is_null() {
        return true;
    }
    let ids = slice::from_raw_parts(bound_texture_ids, count);
    pipeline_state::doesnt_sample_attachment(attachment_tex_id, attachment_resolve_tex_id, ids)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_should_set_blend_constants(
    src_coeff: u8,
    dst_coeff: u8,
) -> bool {
    let src = GrBlendCoeff::from_u8(src_coeff).unwrap_or(GrBlendCoeff::Illegal);
    let dst = GrBlendCoeff::from_u8(dst_coeff).unwrap_or(GrBlendCoeff::Illegal);
    pipeline_state::should_set_blend_constants(src, dst)
}

// ============================================================================
// 6. Ops Render Pass (`GrMtlOpsRenderPass.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<GaneshMtlGpuIRect> for IRect {
    fn from(r: GaneshMtlGpuIRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<IRect> for GaneshMtlGpuIRect {
    fn from(r: IRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuOpsRenderPassSetupPlan {
    pub color_load_action: u32,
    pub color_store_action: u32,
    pub stencil_load_action: u32,
    pub stencil_store_action: u32,
    pub eager_clear_encoder: bool,
    pub initial_bounds_full: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuResolveSetupPlan {
    pub has_resolve: bool,
    pub store_action: u32,
    pub needs_load_msaa_from_resolve: bool,
    pub native_bounds: GaneshMtlGpuIRect,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuDrawIndexedOffsets {
    pub vertex_offset: usize,
    pub index_offset: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuViewportSpec {
    pub origin_x: f64,
    pub origin_y: f64,
    pub width: f64,
    pub height: f64,
    pub znear: f64,
    pub zfar: f64,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_gr_to_mtl_primitive(gr_prim: u8) -> u32 {
    let prim = GrPrimitiveType::from_u8(gr_prim).unwrap_or(GrPrimitiveType::Triangles);
    ops_render_pass::gr_to_mtl_primitive(prim) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_triangle_fill_mode(
    caps_wireframe: bool,
    pipeline_wireframe: bool,
) -> u32 {
    ops_render_pass::triangle_fill_mode(caps_wireframe, pipeline_wireframe) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_ops_render_pass_setup(
    color_load: u8,
    color_store: u8,
    stencil_load: u8,
    stencil_store: u8,
) -> GaneshMtlGpuOpsRenderPassSetupPlan {
    let p = ops_render_pass::plan_ops_render_pass_setup(
        GrLoadOp::from_u8(color_load).unwrap_or(GrLoadOp::Load),
        GrStoreOp::from_u8(color_store).unwrap_or(GrStoreOp::Store),
        GrLoadOp::from_u8(stencil_load).unwrap_or(GrLoadOp::Load),
        GrStoreOp::from_u8(stencil_store).unwrap_or(GrStoreOp::Store),
    );
    GaneshMtlGpuOpsRenderPassSetupPlan {
        color_load_action: p.color_load_action as u32,
        color_store_action: p.color_store_action as u32,
        stencil_load_action: p.stencil_load_action as u32,
        stencil_store_action: p.stencil_store_action as u32,
        eager_clear_encoder: p.eager_clear_encoder,
        initial_bounds_full: p.initial_bounds_full,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_resolve_setup(
    has_resolve: bool,
    color_load_action: u32,
    width: i32,
    height: i32,
    is_top_left: bool,
) -> GaneshMtlGpuResolveSetupPlan {
    let load = command_buffer::MtlLoadAction::from_u32(color_load_action)
        .unwrap_or(command_buffer::MtlLoadAction::DontCare);
    let p = ops_render_pass::plan_resolve_setup(has_resolve, load, width, height, is_top_left);
    GaneshMtlGpuResolveSetupPlan {
        has_resolve: p.has_resolve,
        store_action: p.store_action as u32,
        needs_load_msaa_from_resolve: p.needs_load_msaa_from_resolve,
        native_bounds: p.native_bounds.into(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_compute_pipeline_bounds(
    rt_width: i32,
    rt_height: i32,
    has_dst_read_bounds: bool,
    dst_read_bounds: GaneshMtlGpuIRect,
) -> GaneshMtlGpuIRect {
    ops_render_pass::compute_pipeline_bounds(
        rt_width,
        rt_height,
        has_dst_read_bounds,
        dst_read_bounds.into(),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_compute_combined_scissor(
    pipeline_bounds: GaneshMtlGpuIRect,
    scissor: GaneshMtlGpuIRect,
) -> GaneshMtlGpuIRect {
    ops_render_pass::compute_combined_scissor(pipeline_bounds.into(), scissor.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_clear_stencil_value(
    stencil_bit_count: i32,
    inside_stencil_mask: bool,
) -> u32 {
    ops_render_pass::clear_stencil_value(stencil_bit_count, inside_stencil_mask)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_vertex_buffer_binding_index(
    input_buffer_index: usize,
) -> i32 {
    match ops_render_pass::vertex_buffer_binding_index(input_buffer_index) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_draw_indexed_offsets(
    vertex_stride: usize,
    base_vertex: i32,
    base_index: i32,
) -> GaneshMtlGpuDrawIndexedOffsets {
    let o = ops_render_pass::compute_draw_indexed_offsets(vertex_stride, base_vertex, base_index);
    GaneshMtlGpuDrawIndexedOffsets {
        vertex_offset: o.vertex_offset,
        index_offset: o.index_offset,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_draw_indexed_instanced_offset(base_index: i32) -> usize {
    ops_render_pass::compute_draw_indexed_instanced_offset(base_index)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_viewport_from_dimensions(
    width: i32,
    height: i32,
) -> GaneshMtlGpuViewportSpec {
    let vp = ops_render_pass::viewport_from_dimensions(width, height);
    GaneshMtlGpuViewportSpec {
        origin_x: vp.origin_x,
        origin_y: vp.origin_y,
        width: vp.width,
        height: vp.height,
        znear: vp.znear,
        zfar: vp.zfar,
    }
}

// ============================================================================
// 7. Render Target (`GrMtlRenderTarget.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct GaneshMtlGpuWrappedRenderTargetPlan {
    pub mode: u32,
    pub requires_manual_msaa_resolve: bool,
    pub label: *const c_char,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_renderpass_features_to_index(
    has_resolve: bool,
    has_stencil: bool,
) -> i32 {
    render_target::renderpass_features_to_index(has_resolve, has_stencil) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_wrapped_render_target(
    sample_cnt: i32,
    texture_sample_count: i32,
    format_renderable: bool,
) -> GaneshMtlGpuWrappedRenderTargetPlan {
    let p = render_target::plan_wrapped_render_target(
        sample_cnt,
        texture_sample_count,
        format_renderable,
    );
    GaneshMtlGpuWrappedRenderTargetPlan {
        mode: p.mode as u32,
        requires_manual_msaa_resolve: p.requires_manual_msaa_resolve,
        label: p.label_cstr.as_ptr() as *const c_char,
    }
}

// ============================================================================
// 8. Resource Provider (`GrMtlResourceProvider.mm`)
// ============================================================================

pub struct GaneshMtlGpuPipelineCache(PipelineStateCacheTracker);

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_msaa_load_msl_source() -> *const c_char {
    resource_provider::MSAA_LOAD_MSL_SOURCE_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_pipeline_cache_create(
    max_count: usize,
) -> *mut GaneshMtlGpuPipelineCache {
    Box::into_raw(Box::new(GaneshMtlGpuPipelineCache(
        PipelineStateCacheTracker::new(max_count),
    )))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_pipeline_cache_destroy(
    cache: *mut GaneshMtlGpuPipelineCache,
) {
    if !cache.is_null() {
        drop(Box::from_raw(cache));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_pipeline_cache_reset(
    cache: *mut GaneshMtlGpuPipelineCache,
) {
    if !cache.is_null() {
        (*cache).0.reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_pipeline_cache_lookup(
    cache: *mut GaneshMtlGpuPipelineCache,
    key: *const u8,
    key_len: usize,
) -> u32 {
    if cache.is_null() || (key_len > 0 && key.is_null()) {
        return resource_provider::PipelineCacheLookupAction::CompileMiss as u32;
    }
    let slice = if key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(key, key_len)
    };
    (*cache).0.lookup(slice) as u32
}

// ============================================================================
// 9. GPU Execution (`GrMtlGpu.mm`, `GrMtlDirectContext.mm`, `GrMtlTrampoline.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuUploadMipPlan {
    pub level: i32,
    pub width: i32,
    pub height: i32,
    pub trim_row_bytes: usize,
    pub aligned_row_bytes: usize,
    pub bytes_per_image: usize,
    pub offset: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuUploadTextureSummary {
    pub valid: bool,
    pub no_op: bool,
    pub desired_alignment: usize,
    pub staging_alignment: usize,
    pub combined_buffer_size: usize,
    pub mark_mipmaps_dirty: bool,
    pub mip_count: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuClearMipPlan {
    pub level: i32,
    pub width: i32,
    pub height: i32,
    pub row_bytes: usize,
    pub bytes_per_image: usize,
    pub offset: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuClearTextureSummary {
    pub valid: bool,
    pub no_op: bool,
    pub staging_alignment: usize,
    pub combined_buffer_size: usize,
    pub mip_count: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuBackendTextureDescPlan {
    pub valid: bool,
    pub pixel_format: u32,
    pub width: u32,
    pub height: u32,
    pub mipmap_level_count: u32,
    pub sample_count: u32,
    pub storage_mode: u32,
    pub usage: u32,
    pub texture_type: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuTransferPixelsPlan {
    pub valid: bool,
    pub row_bytes: usize,
    pub image_bytes: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuLoadMsaaUniforms {
    pub pos_xform_0: f32,
    pub pos_xform_1: f32,
    pub pos_xform_2: f32,
    pub pos_xform_3: f32,
    pub texture_width: i32,
    pub texture_height: i32,
    pub pad_0: i32,
    pub pad_1: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuSubmitPlan {
    pub commit_current: bool,
    pub wait_for_outstanding_on_idle: bool,
    pub check_finished_on_idle: bool,
    pub call_current_finished_callbacks_on_idle: bool,
    pub wait_until_completed: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_validate_make(
    has_device: bool,
    has_queue: bool,
    os_supported: bool,
) -> u32 {
    gpu_exec::validate_gpu_make(has_device, has_queue, os_supported) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_check_max_blit_width(width: i32) -> bool {
    gpu_exec::check_max_blit_width(width)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_format_to_clear_colortype(mtl_format: u32) -> u32 {
    gpu_exec::mtl_format_to_backend_tex_clear_colortype(mtl_format) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_plan_upload_to_texture(
    rect_width: i32,
    rect_height: i32,
    bpp: usize,
    min_buffer_alignment: usize,
    texture_mip_level_count: i32,
    has_pixels_per_level: *const bool,
    mip_level_count: usize,
    out_mips: *mut GaneshMtlGpuUploadMipPlan,
    out_mips_cap: usize,
) -> GaneshMtlGpuUploadTextureSummary {
    if mip_level_count == 0 || has_pixels_per_level.is_null() {
        return GaneshMtlGpuUploadTextureSummary::default();
    }
    let flags = slice::from_raw_parts(has_pixels_per_level, mip_level_count);
    let plan = gpu_exec::plan_upload_to_texture(
        rect_width,
        rect_height,
        bpp,
        min_buffer_alignment,
        texture_mip_level_count,
        flags,
    );
    if plan.valid && !plan.no_op && !out_mips.is_null() {
        let copy_len = plan.mips.len().min(out_mips_cap);
        let dst = slice::from_raw_parts_mut(out_mips, copy_len);
        for (slot, m) in dst.iter_mut().zip(plan.mips.iter()) {
            *slot = GaneshMtlGpuUploadMipPlan {
                level: m.level,
                width: m.width,
                height: m.height,
                trim_row_bytes: m.trim_row_bytes,
                aligned_row_bytes: m.aligned_row_bytes,
                bytes_per_image: m.bytes_per_image,
                offset: m.offset,
            };
        }
    }
    GaneshMtlGpuUploadTextureSummary {
        valid: plan.valid,
        no_op: plan.no_op,
        desired_alignment: plan.desired_alignment,
        staging_alignment: plan.staging_alignment,
        combined_buffer_size: plan.combined_buffer_size,
        mark_mipmaps_dirty: plan.mark_mipmaps_dirty,
        mip_count: plan.mips.len(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_mtl_gpu_plan_clear_texture(
    width: i32,
    height: i32,
    mip_level_count: i32,
    bpp: usize,
    level_mask: u32,
    min_buffer_alignment: usize,
    out_mips: *mut GaneshMtlGpuClearMipPlan,
    out_mips_cap: usize,
) -> GaneshMtlGpuClearTextureSummary {
    let plan = gpu_exec::plan_clear_texture(
        width,
        height,
        mip_level_count,
        bpp,
        level_mask,
        min_buffer_alignment,
    );
    if plan.valid && !plan.no_op && !out_mips.is_null() {
        let copy_len = plan.mips.len().min(out_mips_cap);
        let dst = slice::from_raw_parts_mut(out_mips, copy_len);
        for (slot, m) in dst.iter_mut().zip(plan.mips.iter()) {
            *slot = GaneshMtlGpuClearMipPlan {
                level: m.level,
                width: m.width,
                height: m.height,
                row_bytes: m.row_bytes,
                bytes_per_image: m.bytes_per_image,
                offset: m.offset,
            };
        }
    }
    GaneshMtlGpuClearTextureSummary {
        valid: plan.valid,
        no_op: plan.no_op,
        staging_alignment: plan.staging_alignment,
        combined_buffer_size: plan.combined_buffer_size,
        mip_count: plan.mips.len(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_backend_texture_desc(
    mtl_format: u32,
    width: i32,
    height: i32,
    sample_cnt: i32,
    texturable: bool,
    renderable: bool,
    mipmapped: bool,
    format_is_texturable: bool,
    format_is_renderable: bool,
) -> GaneshMtlGpuBackendTextureDescPlan {
    let p = gpu_exec::plan_backend_texture_descriptor(
        mtl_format,
        width,
        height,
        sample_cnt,
        texturable,
        renderable,
        mipmapped,
        format_is_texturable,
        format_is_renderable,
    );
    GaneshMtlGpuBackendTextureDescPlan {
        valid: p.valid,
        pixel_format: p.pixel_format,
        width: p.width,
        height: p.height,
        mipmap_level_count: p.mipmap_level_count,
        sample_count: p.sample_count,
        storage_mode: p.storage_mode,
        usage: p.usage,
        texture_type: p.texture_type,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_read_or_transfer_from(
    rect_width: i32,
    rect_height: i32,
    surface_color_type: u32,
    buffer_color_type: u32,
    bpp: usize,
    format_bpp: usize,
    check_format_bpp: bool,
    offset: usize,
) -> GaneshMtlGpuTransferPixelsPlan {
    let p = gpu_exec::plan_read_or_transfer_from(
        rect_width,
        rect_height,
        surface_color_type,
        buffer_color_type,
        bpp,
        format_bpp,
        check_format_bpp,
        offset,
    );
    GaneshMtlGpuTransferPixelsPlan {
        valid: p.valid,
        row_bytes: p.row_bytes,
        image_bytes: p.image_bytes,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_transfer_pixels_to(
    rect_width: i32,
    rect_height: i32,
    texture_color_type: u32,
    buffer_color_type: u32,
    bpp: usize,
    format_bpp: usize,
    offset: usize,
    row_bytes: usize,
) -> GaneshMtlGpuTransferPixelsPlan {
    let p = gpu_exec::plan_transfer_pixels_to(
        rect_width,
        rect_height,
        texture_color_type,
        buffer_color_type,
        bpp,
        format_bpp,
        offset,
        row_bytes,
    );
    GaneshMtlGpuTransferPixelsPlan {
        valid: p.valid,
        row_bytes: p.row_bytes,
        image_bytes: p.image_bytes,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_select_copy_surface_strategy(
    src_width: i32,
    src_height: i32,
    dst_width: i32,
    dst_height: i32,
    can_resolve: bool,
    src_framebuffer_only: bool,
    dst_framebuffer_only: bool,
    can_blit: bool,
) -> u32 {
    gpu_exec::select_copy_surface_strategy(
        src_width,
        src_height,
        dst_width,
        dst_height,
        can_resolve,
        src_framebuffer_only,
        dst_framebuffer_only,
        can_blit,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_compute_load_msaa_uniforms(
    src_left: i32,
    src_top: i32,
    src_width: i32,
    src_height: i32,
    dst_width: i32,
    dst_height: i32,
) -> GaneshMtlGpuLoadMsaaUniforms {
    let u = gpu_exec::compute_load_msaa_from_resolve_uniforms(
        src_left, src_top, src_width, src_height, dst_width, dst_height,
    );
    GaneshMtlGpuLoadMsaaUniforms {
        pos_xform_0: u.pos_xform[0],
        pos_xform_1: u.pos_xform[1],
        pos_xform_2: u.pos_xform[2],
        pos_xform_3: u.pos_xform[3],
        texture_width: u.texture_size[0],
        texture_height: u.texture_size[1],
        pad_0: u.pad[0],
        pad_1: u.pad[1],
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_submit(
    has_current_cmd_buffer: bool,
    current_has_work: bool,
    force_sync: bool,
) -> GaneshMtlGpuSubmitPlan {
    let p = gpu_exec::plan_submit_command_buffer(
        has_current_cmd_buffer,
        current_has_work,
        force_sync,
    );
    GaneshMtlGpuSubmitPlan {
        commit_current: p.commit_current,
        wait_for_outstanding_on_idle: p.wait_for_outstanding_on_idle,
        check_finished_on_idle: p.check_finished_on_idle,
        call_current_finished_callbacks_on_idle: p.call_current_finished_callbacks_on_idle,
        wait_until_completed: p.wait_until_completed,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_can_regenerate_mipmaps(
    format_is_renderable_1x: bool,
    mtl_pixel_format: u32,
) -> bool {
    gpu_exec::can_regenerate_mipmaps(format_is_renderable_1x, mtl_pixel_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_device_location_str(location: u32) -> *const c_char {
    gpu_exec::device_location_to_cstr_bytes(location).as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_rw_texture_tier_str(tier: u32) -> *const c_char {
    gpu_exec::read_write_texture_tier_to_cstr_bytes(tier).as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_arg_buffers_tier_str(tier: u32) -> *const c_char {
    gpu_exec::argument_buffers_tier_to_cstr_bytes(tier).as_ptr() as *const c_char
}

// ============================================================================
// 10. Surface (`SkSurface_GaneshMtl.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GaneshMtlGpuSurfaceWrapPlan {
    pub width: i32,
    pub height: i32,
    pub sample_cnt: i32,
    pub requires_manual_msaa_resolve: bool,
    pub wrap_as_render_target_only: bool,
    pub pass_texture_info: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_mtl_gpu_plan_wrap_surface(
    drawable_width: f64,
    drawable_height: f64,
    sample_cnt: i32,
    framebuffer_only: bool,
) -> GaneshMtlGpuSurfaceWrapPlan {
    let p = surface::plan_wrap_metal_surface(
        drawable_width,
        drawable_height,
        sample_cnt,
        framebuffer_only,
    );
    GaneshMtlGpuSurfaceWrapPlan {
        width: p.width,
        height: p.height,
        sample_cnt: p.sample_cnt,
        requires_manual_msaa_resolve: p.requires_manual_msaa_resolve,
        wrap_as_render_target_only: p.wrap_as_render_target_only,
        pass_texture_info: p.pass_texture_info,
    }
}
